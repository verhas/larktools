//! The objects a script works with: `ctx` (api.md §4) and files and documents (api.md §3).

use std::fmt;
use std::sync::Arc;

use allocative::Allocative;
use anyhow::{anyhow, bail};
use starlark::environment::{Methods, MethodsBuilder};
use starlark::starlark_module;
use starlark::starlark_simple_value;
use starlark::values::bytes::StarlarkBytes;
use starlark::values::dict::AllocDict;
use starlark::values::list::AllocList;
use starlark::values::none::NoneType;
use starlark::values::{Heap, NoSerialize, ProvidesStaticType, StarlarkValue, Value, ValueLike, starlark_value};

use super::state::{API_VERSION, Content, Message, Newline, OptValue, Outcome, Phase, RunState};
use crate::fs::ProjectPath;
use crate::time::Time;

pub(crate) fn err(e: impl fmt::Display) -> starlark::Error {
    starlark::Error::new_other(anyhow!("{e}"))
}

// ---------------------------------------------------------------------------------------------------
// Files and documents
// ---------------------------------------------------------------------------------------------------

/// A project file read by a script (`f.file(...)`, `f.glob(...)`).
#[derive(Debug)]
pub struct FileData {
    pub display: String,
    pub root_path: ProjectPath,
    pub bytes: Vec<u8>,
    pub content: Content,
}

#[derive(Debug, Clone)]
pub enum FileKind {
    /// A document: an index into the run's documents.
    Doc(usize),
    File(Arc<FileData>),
}

/// A file or document as a Starlark value.
#[derive(Debug, ProvidesStaticType, NoSerialize, Allocative)]
pub struct FileObj {
    #[allocative(skip)]
    pub state: Arc<RunState>,
    #[allocative(skip)]
    pub kind: FileKind,
}

starlark_simple_value!(FileObj);

impl fmt::Display for FileObj {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.kind {
            FileKind::Doc(i) => write!(f, "<document {}>", self.state.docs[*i].display),
            FileKind::File(d) => write!(f, "<file {}>", d.display),
        }
    }
}

#[starlark_value(type = "file")]
impl<'v> StarlarkValue<'v> for FileObj {
    fn get_methods() -> Option<&'static Methods> {
        Some(FILE_METHODS.methods())
    }
}

impl FileObj {
    fn display(&self) -> &str {
        match &self.kind {
            FileKind::Doc(i) => &self.state.docs[*i].display,
            FileKind::File(d) => &d.display,
        }
    }

    fn doc_index(&self) -> Option<usize> {
        match self.kind {
            FileKind::Doc(i) => Some(i),
            FileKind::File(_) => None,
        }
    }

    /// Fails if this is a document that is already finished (D44).
    fn usable(&self) -> anyhow::Result<()> {
        if let Some(i) = self.doc_index() {
            let m = self.state.lock();
            if m.outcomes[i] != Outcome::Open {
                bail!("{} was already finished ({}); a finished document cannot be used", self.display(), m.outcomes[i].name());
            }
        }
        Ok(())
    }

    fn content(&self) -> &Content {
        match &self.kind {
            FileKind::Doc(i) => &self.state.contents[*i],
            FileKind::File(d) => &d.content,
        }
    }

    fn bytes(&self) -> &[u8] {
        match &self.kind {
            FileKind::Doc(i) => &self.state.docs[*i].bytes,
            FileKind::File(d) => &d.bytes,
        }
    }

    fn dir(&self) -> ProjectPath {
        match &self.kind {
            FileKind::Doc(i) => self.state.docs[*i].dir.clone(),
            FileKind::File(d) => d.root_path.parent(),
        }
    }

    fn text(&self) -> anyhow::Result<&str> {
        self.usable()?;
        self.content()
            .text
            .as_deref()
            .ok_or_else(|| anyhow!("{}: not UTF-8 text; use .bytes (D35)", self.display()))
    }

    fn doc_only(&self, what: &str) -> anyhow::Result<usize> {
        self.doc_index().ok_or_else(|| anyhow!("{}: `{what}` is for documents only; only documents can be changed (D13)", self.display()))
    }

    fn message(&self, text: &str, line: Option<i32>, error: bool) -> anyhow::Result<()> {
        self.usable()?;
        let mut m = self.state.lock();
        let doc = self.doc_index();
        if error {
            match doc {
                Some(i) => {
                    m.doc_errors.insert(i);
                }
                None => m.run_error = true,
            }
        }
        m.messages.push(Message { doc, file: Some(self.display().to_owned()), line, error, text: text.to_owned() });
        Ok(())
    }

    fn finish(&self, what: &str, outcome: Outcome) -> anyhow::Result<()> {
        let i = self.doc_only(what)?;
        self.usable()?;
        if self.state.phase == Phase::TimeGenerated {
            bail!("{}: time_generated must not finish the document (D62)", self.display());
        }
        let mut m = self.state.lock();
        m.outcomes[i] = if m.doc_errors.contains(&i) { Outcome::Failed } else { outcome };
        Ok(())
    }
}

/// Creates a file object for a project file at `path`, displayed as `display`. `None` if it does not
/// exist for scripts (missing, secret, ignored, outside the root).
fn project_file(state: &Arc<RunState>, path: ProjectPath, display: String) -> Option<FileObj> {
    let bytes = state.read_project_file(&path)?;
    let content = Content::of(&bytes);
    let data = FileData { display, root_path: path, bytes, content };
    Some(FileObj { state: state.clone(), kind: FileKind::File(Arc::new(data)) })
}

fn open_file(state: &Arc<RunState>, dir: &ProjectPath, spec: &str) -> anyhow::Result<FileObj> {
    state.need_level(2, "file()")?;
    let path = state.resolve(dir, spec)?;
    project_file(state, path, spec.to_owned()).ok_or_else(|| anyhow!("{spec}: no such file"))
}

fn file_exists(state: &Arc<RunState>, dir: &ProjectPath, spec: &str) -> anyhow::Result<bool> {
    state.need_level(2, "exists()")?;
    let Ok(path) = state.resolve(dir, spec) else { return Ok(false) };
    Ok(state.sandbox.exists(&path))
}

/// Unix shell glob over the readable project files (spec §6.4, D40).
fn glob_files(state: &Arc<RunState>, dir: &ProjectPath, pattern: &str) -> anyhow::Result<Vec<FileObj>> {
    state.need_level(3, "glob()")?;
    let full = state.resolve(dir, pattern)?;
    let matcher = globset::GlobBuilder::new(full.as_str())
        .literal_separator(true)
        .backslash_escape(true)
        .build()
        .map_err(|e| anyhow!("glob {pattern:?}: {e}"))?
        .compile_matcher();
    let pattern_hidden: Vec<bool> = full.components().map(|c| c.starts_with('.')).collect();
    let rooted = pattern.starts_with("//");
    let mut out = Vec::new();
    for path in state.sandbox.list_files()? {
        if !matcher.is_match(path.as_str()) {
            continue;
        }
        // `*` and `?` do not match a leading dot unless the pattern spells it.
        let hidden = path.components().enumerate().any(|(k, c)| c.starts_with('.') && !pattern_hidden.get(k).copied().unwrap_or(false));
        if hidden {
            continue;
        }
        let display = match (rooted, path.strip_dir(dir)) {
            (false, Some(rel)) => rel.to_owned(),
            _ => format!("//{path}"),
        };
        if let Some(f) = project_file(state, path, display) {
            out.push(f);
        }
    }
    Ok(out)
}

starlark::methods_static!(FILE_METHODS = file_methods);

#[starlark_module]
fn file_methods(builder: &mut MethodsBuilder) {
    /// The path as written by the user or the script.
    #[starlark(attribute)]
    fn path(this: &FileObj) -> starlark::Result<String> {
        this.usable().map_err(err)?;
        Ok(this.display().to_owned())
    }

    /// `//docs/a.md`; None for stdin.
    #[starlark(attribute)]
    fn root_path<'v>(this: &FileObj, heap: Heap<'v>) -> starlark::Result<Value<'v>> {
        this.usable().map_err(err)?;
        let rp = match &this.kind {
            FileKind::Doc(i) => this.state.docs[*i].root_path.clone(),
            FileKind::File(d) => Some(d.root_path.clone()),
        };
        Ok(match rp {
            Some(p) => heap.alloc(format!("//{}", p.as_str())),
            None => Value::new_none(),
        })
    }

    /// The last path segment.
    #[starlark(attribute)]
    fn name(this: &FileObj) -> starlark::Result<String> {
        this.usable().map_err(err)?;
        Ok(this.display().rsplit('/').next().unwrap_or("").to_owned())
    }

    /// The content as normalised text.
    #[starlark(attribute)]
    fn text<'v>(this: &FileObj, heap: Heap<'v>) -> starlark::Result<Value<'v>> {
        Ok(heap.alloc(this.text().map_err(err)?))
    }

    /// The lines of the text: a new list on every access.
    #[starlark(attribute)]
    fn lines<'v>(this: &FileObj, heap: Heap<'v>) -> starlark::Result<Value<'v>> {
        let text = this.text().map_err(err)?;
        Ok(heap.alloc(AllocList(text.split('\n'))))
    }

    /// The raw content.
    #[starlark(attribute)]
    fn bytes<'v>(this: &FileObj, heap: Heap<'v>) -> starlark::Result<Value<'v>> {
        this.usable().map_err(err)?;
        Ok(heap.alloc(this.bytes()))
    }

    #[starlark(attribute)]
    fn is_text(this: &FileObj) -> starlark::Result<bool> {
        this.usable().map_err(err)?;
        Ok(this.content().text.is_some())
    }

    /// `"\n"`, `"\r\n"`, or None for mixed line endings.
    #[starlark(attribute)]
    fn newline<'v>(this: &FileObj, heap: Heap<'v>) -> starlark::Result<Value<'v>> {
        this.usable().map_err(err)?;
        Ok(match this.content().newline {
            Newline::Lf => heap.alloc("\n"),
            Newline::CrLf => heap.alloc("\r\n"),
            Newline::Mixed => Value::new_none(),
        })
    }

    #[starlark(attribute)]
    fn bom(this: &FileObj) -> starlark::Result<bool> {
        this.usable().map_err(err)?;
        Ok(this.content().bom)
    }

    /// The document's position in `docs`.
    #[starlark(attribute)]
    fn index(this: &FileObj) -> starlark::Result<i32> {
        this.usable().map_err(err)?;
        Ok(this.doc_only("index").map_err(err)? as i32)
    }

    /// When the document's content was last generated, from `time_generated` (D62).
    #[starlark(attribute)]
    fn time<'v>(this: &FileObj, heap: Heap<'v>) -> starlark::Result<Value<'v>> {
        this.usable().map_err(err)?;
        let i = this.doc_only("time").map_err(err)?;
        Ok(match this.state.docs[i].time {
            Some(t) => heap.alloc(t),
            None => Value::new_none(),
        })
    }

    /// Level 2: the file at `path`, relative to this file's directory or `//` from the root.
    fn file(this: &FileObj, #[starlark(require = pos)] path: &str) -> starlark::Result<FileObj> {
        this.usable().map_err(err)?;
        open_file(&this.state, &this.dir(), path).map_err(err)
    }

    /// Level 2: whether `path` exists for scripts.
    fn exists(this: &FileObj, #[starlark(require = pos)] path: &str) -> starlark::Result<bool> {
        this.usable().map_err(err)?;
        file_exists(&this.state, &this.dir(), path).map_err(err)
    }

    /// Level 3: the matching files, sorted.
    fn glob<'v>(this: &FileObj, #[starlark(require = pos)] pattern: &str, heap: Heap<'v>) -> starlark::Result<Value<'v>> {
        this.usable().map_err(err)?;
        let files = glob_files(&this.state, &this.dir(), pattern).map_err(err)?;
        Ok(heap.alloc(AllocList(files)))
    }

    fn warn(
        this: &FileObj,
        #[starlark(require = pos)] message: &str,
        #[starlark(default = NoneType)] line: Value,
    ) -> starlark::Result<NoneType> {
        this.message(message, line_arg(line)?, false).map_err(err)?;
        Ok(NoneType)
    }

    fn error(
        this: &FileObj,
        #[starlark(require = pos)] message: &str,
        #[starlark(default = NoneType)] line: Value,
    ) -> starlark::Result<NoneType> {
        this.message(message, line_arg(line)?, true).map_err(err)?;
        Ok(NoneType)
    }

    /// Finishes the document with new content (`str` or `bytes`).
    fn propose<'v>(this: &FileObj, #[starlark(require = pos)] content: Value<'v>) -> starlark::Result<NoneType> {
        let i = this.doc_only("propose").map_err(err)?;
        let bytes = if let Some(s) = content.unpack_str() {
            this.state.contents[i].encode(s)
        } else if let Some(b) = content.downcast_ref::<StarlarkBytes>() {
            b.as_bytes().to_vec()
        } else {
            return Err(err(format!("propose: expected str or bytes, got {}", content.get_type())));
        };
        this.finish("propose", Outcome::Proposed(bytes)).map_err(err)?;
        Ok(NoneType)
    }

    /// Finishes the document: nothing to change, and it is fine.
    fn checked(this: &FileObj) -> starlark::Result<NoneType> {
        this.finish("checked", Outcome::Checked).map_err(err)?;
        Ok(NoneType)
    }

    /// Finishes the document: no new content, and it is not fine.
    fn failed(this: &FileObj, #[starlark(require = pos)] message: &str) -> starlark::Result<NoneType> {
        this.doc_only("failed").map_err(err)?;
        this.message(message, None, true).map_err(err)?;
        this.finish("failed", Outcome::Failed).map_err(err)?;
        Ok(NoneType)
    }
}

fn line_arg(line: Value) -> starlark::Result<Option<i32>> {
    if line.is_none() {
        return Ok(None);
    }
    match line.unpack_i32() {
        Some(n) if n >= 1 => Ok(Some(n)),
        _ => Err(err(format!("line must be an int >= 1 or None, got {}", line.to_repr()))),
    }
}

// ---------------------------------------------------------------------------------------------------
// ctx
// ---------------------------------------------------------------------------------------------------

#[derive(Debug, ProvidesStaticType, NoSerialize, Allocative)]
pub struct Ctx {
    #[allocative(skip)]
    pub state: Arc<RunState>,
}

starlark_simple_value!(Ctx);

impl fmt::Display for Ctx {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "<ctx {}>", self.state.command)
    }
}

#[starlark_value(type = "ctx")]
impl<'v> StarlarkValue<'v> for Ctx {
    fn get_methods() -> Option<&'static Methods> {
        Some(CTX_METHODS.methods())
    }
}

/// The type an option converts to (D45, D58).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OptKind {
    Bool,
    Int,
    Str,
    List,
    Any,
}

fn kind_of_default(v: Value) -> anyhow::Result<OptKind> {
    Ok(match v.get_type() {
        "bool" => OptKind::Bool,
        "int" => OptKind::Int,
        "string" => OptKind::Str,
        "list" => OptKind::List,
        "NoneType" => OptKind::Any,
        other => bail!("option default must be bool, int, str, list or None, not {other}"),
    })
}

fn kind_of_type(v: Value) -> anyhow::Result<OptKind> {
    // `type=int` passes the builtin; its string form names it.
    let name = v.unpack_str().map(str::to_owned).unwrap_or_else(|| v.to_str());
    Ok(match name.as_str() {
        "bool" | "<function bool>" => OptKind::Bool,
        "int" | "<function int>" => OptKind::Int,
        "str" | "<function str>" => OptKind::Str,
        "list" | "<function list>" => OptKind::List,
        other => bail!("option type must be bool, int, str or list, not {other}"),
    })
}

fn convert<'v>(name: &str, kind: OptKind, given: &OptValue, heap: Heap<'v>) -> anyhow::Result<Value<'v>> {
    Ok(match (kind, given) {
        (OptKind::Bool | OptKind::Any, OptValue::Flag) => Value::new_bool(true),
        (_, OptValue::Flag) => bail!("`--{name}` needs a value: --{name}=..."),
        (OptKind::Bool, OptValue::Value(v)) => match v.as_str() {
            "true" => Value::new_bool(true),
            "false" => Value::new_bool(false),
            _ => bail!("`--{name}`: expected true or false, got {v:?}"),
        },
        (OptKind::Int, OptValue::Value(v)) => {
            let n: i64 = v.trim().parse().map_err(|_| anyhow!("`--{name}`: not a number: {v:?}"))?;
            heap.alloc(n)
        }
        (OptKind::Str | OptKind::Any, OptValue::Value(v)) => heap.alloc(v.as_str()),
        (OptKind::List, OptValue::Value(v)) => {
            let items: Vec<&str> = if v.is_empty() { Vec::new() } else { v.split(',').collect() };
            heap.alloc(AllocList(items))
        }
    })
}

fn ctx_path<'a>(what: &str, path: &'a str) -> anyhow::Result<&'a str> {
    if !path.starts_with("//") {
        bail!("ctx.{what}({path:?}): ctx takes // paths only; use doc.{what} for paths relative to a document (D41)");
    }
    Ok(path)
}

starlark::methods_static!(CTX_METHODS = ctx_methods);

#[starlark_module]
fn ctx_methods(builder: &mut MethodsBuilder) {
    /// A script option, converted to the type of `default`; without a default the option is mandatory.
    fn option<'v>(
        this: &Ctx,
        #[starlark(require = pos)] name: &str,
        #[starlark(require = pos)] default: Option<Value<'v>>,
        #[starlark(require = named)] r#type: Option<Value<'v>>,
        heap: Heap<'v>,
    ) -> starlark::Result<Value<'v>> {
        let state = &this.state;
        state.lock().asked.insert(name.to_owned());
        let given = state.options.get(name);
        match (default, r#type) {
            (Some(_), Some(_)) => Err(err("ctx.option: give a default or type=, not both")),
            (Some(d), None) => {
                let kind = kind_of_default(d).map_err(err)?;
                match given {
                    Some(g) => convert(name, kind, g, heap).map_err(err),
                    None => Ok(d),
                }
            }
            (None, t) => {
                let kind = match t {
                    Some(t) => kind_of_type(t).map_err(err)?,
                    None => OptKind::Str,
                };
                match given {
                    Some(g) => convert(name, kind, g, heap).map_err(err),
                    None => Err(err(format!("`--{name}` is required"))),
                }
            }
        }
    }

    /// All options as given: `{name: str or True}`. Reading it marks every option as asked for.
    #[starlark(attribute)]
    fn options<'v>(this: &Ctx, heap: Heap<'v>) -> starlark::Result<Value<'v>> {
        this.state.lock().all_asked = true;
        let items: Vec<(&str, Value<'v>)> = this
            .state
            .options
            .iter()
            .map(|(k, v)| {
                let value = match v {
                    OptValue::Flag => Value::new_bool(true),
                    OptValue::Value(s) => heap.alloc(s.as_str()),
                };
                (k.as_str(), value)
            })
            .collect();
        Ok(heap.alloc(AllocDict(items)))
    }

    /// Writes `text` and a newline to the command's output: stdout on the command line, `output` in the
    /// MCP result (D78).
    fn output(this: &Ctx, #[starlark(require = pos)] text: &str) -> starlark::Result<NoneType> {
        if this.state.phase == Phase::TimeGenerated {
            return Err(err("ctx.output cannot be used in time_generated"));
        }
        let mut m = this.state.lock();
        m.output.push_str(text);
        m.output.push('\n');
        Ok(NoneType)
    }

    /// The granted access level, 1–3.
    #[starlark(attribute)]
    fn level(this: &Ctx) -> starlark::Result<i32> {
        Ok(this.state.level as i32)
    }

    /// The name the command was invoked by.
    #[starlark(attribute)]
    fn command(this: &Ctx) -> starlark::Result<String> {
        Ok(this.state.command.clone())
    }

    /// The script API version.
    #[starlark(attribute)]
    fn api(this: &Ctx) -> starlark::Result<i32> {
        let _ = this;
        Ok(API_VERSION)
    }

    /// The run's time (D60); under --check, the document's stored time (D63).
    #[starlark(attribute)]
    fn now(this: &Ctx) -> starlark::Result<Time> {
        this.state.lock().now_read = true;
        Ok(this.state.now)
    }

    /// Fails unless the level and the script API version are at least the ones named (D59).
    fn require(
        this: &Ctx,
        #[starlark(require = named)] level: Option<i32>,
        #[starlark(require = named)] api: Option<i32>,
    ) -> starlark::Result<NoneType> {
        if level.is_none() && api.is_none() {
            return Err(err("ctx.require: name what is required: level=N, api=N"));
        }
        if let Some(l) = level {
            if !(1..=3).contains(&l) {
                return Err(err(format!("ctx.require: level must be 1, 2 or 3, got {l}")));
            }
            this.state.need_level(l as u8, "ctx.require").map_err(err)?;
        }
        if let Some(a) = api
            && a > API_VERSION
        {
            return Err(err(format!(
                "`{}` needs larktools with script API {a}; this larktools has API {API_VERSION}",
                this.state.command
            )));
        }
        Ok(NoneType)
    }

    /// Fails unless every document is valid text in `encoding` (only UTF-8, D35).
    fn accept(this: &Ctx, #[starlark(require = pos)] encoding: &str) -> starlark::Result<NoneType> {
        let norm = encoding.to_ascii_lowercase().replace(['-', '_'], "");
        if norm != "utf8" {
            return Err(err(format!("ctx.accept({encoding:?}): only \"UTF-8\" is supported")));
        }
        let bad: Vec<&str> = this
            .state
            .docs
            .iter()
            .zip(&this.state.contents)
            .filter(|(_, c)| c.text.is_none())
            .map(|(d, _)| d.display.as_str())
            .collect();
        if !bad.is_empty() {
            return Err(err(format!("`{}` accepts UTF-8 text only; not UTF-8: {}", this.state.command, bad.join(", "))));
        }
        Ok(NoneType)
    }

    /// A warning about no particular file.
    fn warn(this: &Ctx, #[starlark(require = pos)] message: &str) -> starlark::Result<NoneType> {
        this.state.lock().messages.push(Message { doc: None, file: None, line: None, error: false, text: message.to_owned() });
        Ok(NoneType)
    }

    /// An error about no particular file: the script goes on, nothing is written (D46, D57).
    fn error(this: &Ctx, #[starlark(require = pos)] message: &str) -> starlark::Result<NoneType> {
        let mut m = this.state.lock();
        m.run_error = true;
        m.messages.push(Message { doc: None, file: None, line: None, error: true, text: message.to_owned() });
        Ok(NoneType)
    }

    /// Level 2: the project file at a `//` path.
    fn file(this: &Ctx, #[starlark(require = pos)] path: &str) -> starlark::Result<FileObj> {
        let p = ctx_path("file", path).map_err(err)?;
        open_file(&this.state, &ProjectPath::root(), p).map_err(err)
    }

    /// Level 2: whether a `//` path exists for scripts.
    fn exists(this: &Ctx, #[starlark(require = pos)] path: &str) -> starlark::Result<bool> {
        let p = ctx_path("exists", path).map_err(err)?;
        file_exists(&this.state, &ProjectPath::root(), p).map_err(err)
    }

    /// Level 3: the files matching a `//` pattern, sorted.
    fn glob<'v>(this: &Ctx, #[starlark(require = pos)] pattern: &str, heap: Heap<'v>) -> starlark::Result<Value<'v>> {
        let p = ctx_path("glob", pattern).map_err(err)?;
        let files = glob_files(&this.state, &ProjectPath::root(), p).map_err(err)?;
        Ok(heap.alloc(AllocList(files)))
    }
}
