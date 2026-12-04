//! Running a command: documents in, runs of `main`, then apply, diff or check (spec §3, §7, D63).

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use starlark::environment::Module;
use starlark::eval::Evaluator;
use starlark::values::list::AllocList;
use starlark::values::ValueLike;

use crate::exit;
use crate::fs::{self, DiskFs, FileSystem, ProjectPath, Sandbox};
use crate::lookup::{self, Environment, Libraries, LoadedCommand};
use crate::script::modules;
use crate::script::objects::{Ctx, FileKind, FileObj};
use crate::script::state::{DocInput, Message, OptValue, Outcome, Phase, RunState};
use crate::time::Time;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Apply,
    Diff,
    Check,
}

/// What the user asked for.
#[derive(Debug, Clone)]
pub struct Request {
    /// The directory larktools was started in; the project root is found from it.
    pub cwd: PathBuf,
    pub home: Option<PathBuf>,
    pub larktools_path: Option<std::ffi::OsString>,
    pub command: String,
    pub options: Vec<(String, OptValue)>,
    pub documents: Vec<String>,
    pub level: u8,
    pub mode: Mode,
    pub partial: bool,
    /// `--bak` (Some(true)), `--no-bak` (Some(false)), or decided per file (None).
    pub bak: Option<bool>,
    /// The run's time: `--now`, `SOURCE_DATE_EPOCH`, or the clock.
    pub now: Time,
    /// Expand document arguments with glob characters (on Windows, whose shells do not; spec §3.3).
    pub expand_globs: bool,
    /// Whether the command name may be an alias: on the command line, not over MCP (D79).
    pub aliases: bool,
}

/// Standard streams, replaceable in tests.
pub struct Io<'a> {
    pub stdin: &'a mut dyn Read,
    pub stdout: &'a mut dyn Write,
    pub stderr: &'a mut dyn Write,
}

/// A failure that ends the invocation with an exit code.
struct Stop {
    code: u8,
    message: String,
}

fn stop(code: u8, message: impl Into<String>) -> Stop {
    Stop { code, message: message.into() }
}

/// Runs a request and returns the exit code (spec §10).
pub fn run(req: &Request, io: &mut Io) -> u8 {
    let report = run_report(req, io);
    if !report.output.is_empty() {
        let _ = io.stdout.write_all(report.output.as_bytes());
    }
    report.code
}

/// What a run did, for callers that report it in another form (the MCP server).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    /// The exit code (spec §10).
    pub code: u8,
    /// The documents written (apply), or that would change (`--diff`, `--check`), as named.
    pub changed: Vec<String>,
    /// What the command wrote with `ctx.output` (D78); [`run`] prints it on stdout.
    pub output: String,
}

/// [`run`], also returning which documents changed and the command's output, without printing it.
pub fn run_report(req: &Request, io: &mut Io) -> Report {
    let mut report = Report::default();
    let code = match run_inner(req, io, &mut report) {
        Ok(code) => code,
        Err(s) => {
            let _ = writeln!(io.stderr, "larktools: {}", s.message);
            s.code
        }
    };
    report.code = code;
    report
}

/// A document with where it lives on disk.
struct Doc {
    input: DocInput,
    /// `None` for stdin.
    file: Option<PathBuf>,
}

fn run_inner(req: &Request, io: &mut Io, report: &mut Report) -> Result<u8, Stop> {
    let disk = DiskFs::discover(&req.cwd).map_err(|e| stop(exit::FILE, e.to_string()))?;
    let root = disk.root().to_path_buf();
    let env = Environment { root: root.clone(), home: req.home.clone(), larktools_path: req.larktools_path.clone() };
    let scopes = lookup::scopes(&env).map_err(|e| stop(exit::USAGE, e.to_string()))?;
    let resolved = lookup::resolve(&scopes, &req.command, req.aliases).map_err(|e| stop(exit::USAGE, e.to_string()))?;
    let cmd_ref = resolved.command;
    if req.documents.is_empty() {
        return Err(stop(
            exit::USAGE,
            format!(
                "no documents given: name the documents for `{0}`, for example `larktools {0} docs/*.md` \
                 (`-` reads standard input; `larktools -h {0}` shows its documentation)",
                req.command
            ),
        ));
    }

    let mut options = BTreeMap::new();
    for (k, v) in &req.options {
        if options.insert(k.clone(), v.clone()).is_some() {
            return Err(stop(exit::USAGE, format!("option `--{k}` given twice")));
        }
    }
    // An alias's options come first; the user's own option of the same name wins (D79).
    for o in resolved.alias.iter().flat_map(|a| &a.options) {
        let body = &o[2..];
        let (k, v) = match body.split_once('=') {
            Some((k, v)) => (k, OptValue::Value(v.to_owned())),
            None => (body, OptValue::Flag),
        };
        options.entry(k.to_owned()).or_insert(v);
    }

    let disk: Arc<dyn FileSystem> = Arc::new(disk);
    let sandbox = Arc::new(Sandbox::new(disk));
    let docs = read_documents(req, &root, &sandbox, io)?;
    let root_components: Vec<String> = root.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();

    let globals = modules::globals();
    let libraries = Libraries::new(&scopes, &globals);
    let cmd = lookup::load_command(&cmd_ref, &libraries).map_err(|e| stop(exit::SCRIPT, e))?;

    let base = Base { cmd: &cmd, globals: &globals, level: req.level, options, sandbox, root_components, root: root.clone() };
    let mut inputs: Vec<DocInput> = docs.iter().map(|d| d.input.clone()).collect();

    // time_generated before main (D62).
    if cmd.time_generated {
        let (times, messages) = time_generated(&base, &inputs, req.now).map_err(|e| stop(exit::SCRIPT, e))?;
        print_messages(io, &messages);
        for (d, t) in inputs.iter_mut().zip(times) {
            d.time = t;
        }
    }

    let result = match req.mode {
        Mode::Check => replay(&base, &inputs, req.now),
        _ => execute(&base, &inputs, req.now, Phase::Main),
    };
    print_messages(io, &result.messages);
    if let Some(e) = &result.stopped {
        let _ = writeln!(io.stderr, "{e}");
        let _ = writeln!(io.stderr, "larktools: `{}` stopped; nothing written", cmd.name);
        return Ok(exit::SCRIPT);
    }
    finish(req, io, &docs, &result, report)
}

/// What every run of one invocation shares.
struct Base<'a> {
    cmd: &'a LoadedCommand,
    globals: &'a starlark::environment::Globals,
    level: u8,
    options: BTreeMap<String, OptValue>,
    sandbox: Arc<Sandbox>,
    root_components: Vec<String>,
    /// The project root, to show script files relative to it in messages.
    root: PathBuf,
}

impl Base<'_> {
    fn state(&self, inputs: &[DocInput], now: Time, phase: Phase) -> Arc<RunState> {
        RunState::new(
            self.cmd.name.clone(),
            self.level,
            now,
            phase,
            inputs.to_vec(),
            self.options.clone(),
            self.sandbox.clone(),
            self.root_components.clone(),
        )
    }
}

/// The result of running `main` once, or of a `--check` replay put together.
#[derive(Debug, Default)]
struct RunResult {
    outcomes: Vec<Outcome>,
    messages: Vec<Message>,
    run_error: bool,
    now_read: bool,
    /// Why the script stopped, if it did: nothing is written (D57).
    stopped: Option<String>,
    /// What `ctx.output` wrote (D78).
    output: String,
}

/// Calls `time_generated(ctx, doc)` for every document (D62).
fn time_generated(base: &Base, inputs: &[DocInput], now: Time) -> Result<(Vec<Option<Time>>, Vec<Message>), String> {
    let state = base.state(inputs, now, Phase::TimeGenerated);
    let times = Module::with_temp_heap(|module| {
        let mut eval = Evaluator::new(&module);
        let heap = module.heap();
        let f = command_function(base, &module, &mut eval, "time_generated").map_err(|e| script_error(base, &e))?;
        let ctx = heap.alloc(Ctx { state: state.clone() });
        let mut times = Vec::new();
        for (i, d) in inputs.iter().enumerate() {
            let doc = heap.alloc(FileObj { state: state.clone(), kind: FileKind::Doc(i) });
            let r = eval.eval_function(f, &[ctx, doc], &[]).map_err(|e| script_error(base, &e))?;
            if r.is_none() {
                times.push(None);
            } else if let Some(t) = r.downcast_ref::<Time>() {
                times.push(Some(*t));
            } else {
                return Err(format!("time_generated({}) must return a time or None, not {}", d.display, r.get_type()));
            }
        }
        Ok(times)
    })?;
    let messages = state.lock().messages.clone();
    Ok((times, messages))
}

/// How an error that stopped a script is shown (D77). A message the script meant for the user
/// (`fail()`) or a refusal by a host function is shown as the command's message with its place in the
/// script; any other error is a bug in the script and keeps the traceback, which its author needs.
/// `LARKTOOLS_TRACEBACK=1` shows the traceback always.
fn script_error(base: &Base, e: &starlark::Error) -> String {
    use starlark::ErrorKind;
    let traceback = std::env::var_os("LARKTOOLS_TRACEBACK").is_some_and(|v| !v.is_empty() && v != "0");
    let place = || {
        e.span().map(|s| {
            let r = s.resolve();
            let file = Path::new(&r.file);
            let file = file.strip_prefix(&base.root).unwrap_or(file);
            format!("{}:{}", file.display(), r.span.begin.line + 1)
        })
    };
    match e.kind() {
        ErrorKind::Fail(m) | ErrorKind::Native(m) | ErrorKind::Other(m) if !traceback => {
            let mut out = format!("{}: {}", base.cmd.name, format!("{m:#}").trim());
            if let Some(p) = place() {
                out.push_str(&format!("\n  (at {p})"));
            }
            out
        }
        _ if traceback => e.to_string(),
        _ => format!(
            "{e}\nThis is a bug in the script of `{}`, not a problem with your documents or options.",
            base.cmd.name
        ),
    }
}

/// A top-level function of the command, as a value in `module`.
fn command_function<'v>(
    base: &Base,
    module: &Module<'v>,
    eval: &mut Evaluator<'v, '_, '_>,
    name: &str,
) -> starlark::Result<starlark::values::Value<'v>> {
    module.import_public_symbols(&base.cmd.module);
    let ast = crate::lang::parse("<larktools>", name).map_err(|e| starlark::Error::new_other(anyhow::anyhow!(e.message)))?;
    eval.eval_module(ast, base.globals)
}

/// Runs `main(ctx, docs)` once with `ctx.now == now`.
fn execute(base: &Base, inputs: &[DocInput], now: Time, phase: Phase) -> RunResult {
    let state = base.state(inputs, now, phase);
    let outcome = Module::with_temp_heap(|module| {
        let mut eval = Evaluator::new(&module);
        let heap = module.heap();
        let main = command_function(base, &module, &mut eval, "main")?;
        let ctx = heap.alloc(Ctx { state: state.clone() });
        let docs: Vec<FileObj> = (0..inputs.len()).map(|i| FileObj { state: state.clone(), kind: FileKind::Doc(i) }).collect();
        let docs = heap.alloc(AllocList(docs));
        eval.eval_function(main, &[ctx, docs], &[]).map(|_| ())
    })
    .map_err(|e| script_error(base, &e));
    let m = state.lock();
    let mut stopped = outcome.err();
    if stopped.is_none() {
        let open: Vec<&str> = m
            .outcomes
            .iter()
            .zip(inputs)
            .filter(|(o, _)| **o == Outcome::Open)
            .map(|(_, d)| d.display.as_str())
            .collect();
        if !open.is_empty() {
            stopped = Some(format!(
                "error: not finished: {}; finish every document with doc.propose, doc.checked or doc.failed",
                open.join(", ")
            ));
        }
    }
    if stopped.is_none() && !m.all_asked {
        let unused: Vec<&String> = base.options.keys().filter(|k| !m.asked.contains(*k)).collect();
        if let Some(k) = unused.first() {
            stopped = Some(format!(
                "error: `--{k}` was not used by `{}` (misspelled, or not valid with the other options given)",
                base.cmd.name
            ));
        }
    }
    RunResult {
        outcomes: m.outcomes.clone(),
        messages: m.messages.clone(),
        run_error: m.run_error,
        now_read: m.now_read,
        stopped,
        output: m.output.clone(),
    }
}

/// `--check`: runs `main` at each document's stored time and judges each document in the run with its
/// own time; one run if the first does not read `ctx.now` (D63).
fn replay(base: &Base, inputs: &[DocInput], now: Time) -> RunResult {
    let time_of = |d: &DocInput| d.time.unwrap_or(now);
    let mut times: Vec<Time> = Vec::new();
    for d in inputs {
        if !times.contains(&time_of(d)) {
            times.push(time_of(d));
        }
    }
    if times.is_empty() {
        times.push(now);
    }
    let first = execute(base, inputs, times[0], Phase::Main);
    if first.stopped.is_some() || !first.now_read || times.len() == 1 {
        return first;
    }
    // Several runs: their outputs differ only by the time; --check shows none (D78).
    let mut combined = RunResult { outcomes: vec![Outcome::Open; inputs.len()], ..RunResult::default() };
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut runs = vec![first];
    for t in &times[1..] {
        runs.push(execute(base, inputs, *t, Phase::Main));
    }
    for (t, r) in times.iter().zip(runs) {
        if let Some(s) = r.stopped {
            combined.stopped = Some(s);
            return combined;
        }
        combined.run_error |= r.run_error;
        for msg in r.messages {
            let keep = match msg.doc {
                Some(i) => time_of(&inputs[i]) == *t,
                None => seen.insert(msg.render()),
            };
            if keep {
                combined.messages.push(msg);
            }
        }
        for (i, o) in r.outcomes.into_iter().enumerate() {
            if time_of(&inputs[i]) == *t {
                combined.outcomes[i] = o;
            }
        }
    }
    combined
}

fn print_messages(io: &mut Io, messages: &[Message]) {
    for m in messages {
        let _ = writeln!(io.stderr, "{}", m.render());
    }
}

/// Reads the documents named on the command line (spec §3.3, §3.4).
fn read_documents(req: &Request, root: &Path, sandbox: &Sandbox, io: &mut Io) -> Result<Vec<Doc>, Stop> {
    let disk = sandbox.fs();
    let mut docs: Vec<Doc> = Vec::new();
    let mut seen: BTreeSet<PathBuf> = BTreeSet::new();
    let cwd = req.cwd.canonicalize().map_err(|e| stop(exit::FILE, format!("{}: {e}", req.cwd.display())))?;
    let cwd_rel = cwd.strip_prefix(root).ok().and_then(|p| p.to_str()).and_then(|p| ProjectPath::new(p).ok()).unwrap_or_default();
    if req.documents.iter().any(|d| d == "-") && req.documents.len() > 1 {
        return Err(stop(exit::USAGE, "`-` (stdin) must be the only document"));
    }
    let mut args = Vec::new();
    for arg in &req.documents {
        if req.expand_globs && crate::glob::has_glob(arg) {
            args.extend(crate::glob::expand(arg, &cwd, root, sandbox, cfg!(windows)).map_err(|(code, m)| stop(code, m))?);
        } else {
            args.push(arg.clone());
        }
    }
    for arg in &args {
        if arg == "-" {
            let mut bytes = Vec::new();
            io.stdin.read_to_end(&mut bytes).map_err(|e| stop(exit::FILE, format!("stdin: {e}")))?;
            docs.push(Doc {
                input: DocInput { display: "-".into(), root_path: None, dir: cwd_rel.clone(), bytes: Arc::new(bytes), time: None },
                file: None,
            });
            continue;
        }
        let path = cwd.join(arg);
        let meta = std::fs::metadata(&path).map_err(|_| stop(exit::FILE, format!("{arg}: no such file")))?;
        if meta.is_dir() {
            return Err(stop(
                exit::USAGE,
                format!("{arg}: is a directory; a command that works on a directory takes it as an option"),
            ));
        }
        let canon = path.canonicalize().map_err(|e| stop(exit::FILE, format!("{arg}: {e}")))?;
        let rel = canon
            .strip_prefix(root)
            .map_err(|_| stop(exit::USAGE, format!("{arg}: outside the project root {}", root.display())))?;
        let root_path = ProjectPath::new(&rel.to_string_lossy()).map_err(|e| stop(exit::USAGE, e.to_string()))?;
        if fs::is_secret(&root_path) {
            return Err(stop(exit::FILE, format!("{arg}: no such file (secrets do not exist for larktools)")));
        }
        if !seen.insert(canon.clone()) {
            return Err(stop(exit::USAGE, format!("{arg}: named twice")));
        }
        let bytes = disk.read(&root_path).map_err(|e| stop(exit::FILE, format!("{arg}: {e}")))?;
        docs.push(Doc {
            input: DocInput { display: arg.clone(), dir: root_path.parent(), root_path: Some(root_path), bytes: Arc::new(bytes), time: None },
            file: Some(canon),
        });
    }
    Ok(docs)
}

/// The new bytes of each changed document.
fn changes(docs: &[Doc], result: &RunResult) -> Vec<(usize, Vec<u8>)> {
    result
        .outcomes
        .iter()
        .enumerate()
        .filter_map(|(i, o)| match o {
            Outcome::Proposed(b) if *b != *docs[i].input.bytes => Some((i, b.clone())),
            _ => None,
        })
        .collect()
}

fn finish(req: &Request, io: &mut Io, docs: &[Doc], result: &RunResult, report: &mut Report) -> Result<u8, Stop> {
    let failed: Vec<&str> = result
        .outcomes
        .iter()
        .enumerate()
        .filter(|(_, o)| **o == Outcome::Failed)
        .map(|(i, _)| docs[i].input.display.as_str())
        .collect();
    let failing = !failed.is_empty() || result.run_error;
    let changed: Vec<(usize, Vec<u8>)> = changes(docs, result)
        .into_iter()
        .filter(|(i, _)| result.outcomes[*i] != Outcome::Failed)
        .collect();
    let filter = docs.len() == 1 && docs[0].file.is_none();
    let failure_note = || -> String {
        let mut parts = Vec::new();
        if !failed.is_empty() {
            parts.push(format!("failed: {}", failed.join(", ")));
        }
        if result.run_error {
            parts.push("the command reported an error".to_owned());
        }
        parts.join("; ")
    };
    // `--check` judges documents only; its runs may be replays at other times (D78).
    if req.mode != Mode::Check {
        report.output = result.output.clone();
    }

    match req.mode {
        Mode::Check => {
            for (i, _) in &changed {
                let _ = writeln!(io.stderr, "{}: would change", docs[*i].input.display);
                report.changed.push(docs[*i].input.display.clone());
            }
            if failing {
                let _ = writeln!(io.stderr, "larktools: {}", failure_note());
                return Ok(exit::SCRIPT);
            }
            Ok(if changed.is_empty() { exit::OK } else { exit::CHANGES })
        }
        Mode::Diff => {
            for (i, new) in &changed {
                let d = &docs[*i].input;
                report.changed.push(d.display.clone());
                let old = String::from_utf8_lossy(&d.bytes);
                let new = String::from_utf8_lossy(new);
                let name = d.root_path.as_ref().map_or_else(|| "-".to_owned(), |p| p.as_str().to_owned());
                let diff = similar::TextDiff::from_lines(old.as_ref(), new.as_ref());
                let _ = write!(io.stdout, "{}", diff.unified_diff().header(&format!("a/{name}"), &format!("b/{name}")));
            }
            if failing {
                let _ = writeln!(io.stderr, "larktools: {}", failure_note());
                return Ok(exit::SCRIPT);
            }
            Ok(exit::OK)
        }
        Mode::Apply => {
            if filter && !report.output.is_empty() {
                // stdout carries the output instead of the unchanged document (D78).
                if !changed.is_empty() {
                    report.output.clear();
                    let _ = writeln!(
                        io.stderr,
                        "larktools: `{}` changed the document and wrote output; with `-` only one can go to stdout",
                        req.command
                    );
                    return Ok(exit::SCRIPT);
                }
                return Ok(if failing { exit::SCRIPT } else { exit::OK });
            }
            if filter {
                let out: &[u8] = match changed.first() {
                    Some((_, b)) if !failing || req.partial => b,
                    _ => &docs[0].input.bytes,
                };
                io.stdout.write_all(out).map_err(|e| stop(exit::FILE, format!("stdout: {e}")))?;
                return Ok(if failing { exit::SCRIPT } else { exit::OK });
            }
            let write_any = !failing || (req.partial && !result.run_error);
            if failing {
                let what = if write_any { "the other documents written (--partial)" } else { "nothing written" };
                let _ = writeln!(io.stderr, "larktools: {}; {what}", failure_note());
            }
            if write_any {
                write_documents(req, io, docs, &changed)?;
                report.changed.extend(changed.iter().map(|(i, _)| docs[*i].input.display.clone()));
            }
            Ok(if failing { exit::SCRIPT } else { exit::OK })
        }
    }
}

/// Writes changed documents safely: all checked against what was read first, each atomically, with a
/// `.bak` copy unless git holds the current content (spec §7, D27).
fn write_documents(req: &Request, io: &mut Io, docs: &[Doc], changed: &[(usize, Vec<u8>)]) -> Result<(), Stop> {
    for (i, _) in changed {
        let d = &docs[*i];
        let file = d.file.as_ref().expect("files only");
        let now = std::fs::read(file).map_err(|e| stop(exit::FILE, format!("{}: {e}", d.input.display)))?;
        if now != *d.input.bytes {
            return Err(stop(exit::FILE, format!("{}: changed on disk while the command ran; nothing written", d.input.display)));
        }
    }
    for (i, bytes) in changed {
        let d = &docs[*i];
        let file = d.file.as_ref().expect("files only");
        if req.bak.unwrap_or_else(|| !git_holds(file)) {
            let mut bak = file.clone().into_os_string();
            bak.push(".bak");
            std::fs::write(&bak, &*d.input.bytes).map_err(|e| stop(exit::FILE, format!("{}.bak: {e}", d.input.display)))?;
        }
        write_atomic(file, bytes).map_err(|e| stop(exit::FILE, format!("{}: {e}", d.input.display)))?;
        let _ = writeln!(io.stderr, "{}: updated", d.input.display);
    }
    Ok(())
}

fn write_atomic(file: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let dir = file.parent().unwrap_or(Path::new("."));
    let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let tmp = dir.join(format!(".{name}.larktools-{}", std::process::id()));
    std::fs::write(&tmp, bytes)?;
    if let Ok(meta) = std::fs::metadata(file) {
        let _ = std::fs::set_permissions(&tmp, meta.permissions());
    }
    std::fs::rename(&tmp, file).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

/// Whether git tracks `file` with no staged or unstaged changes, so a `.bak` copy is not needed.
fn git_holds(file: &Path) -> bool {
    let Some(dir) = file.parent() else { return false };
    let Some(name) = file.file_name() else { return false };
    let git = |args: &[&std::ffi::OsStr]| std::process::Command::new("git").arg("-C").arg(dir).args(args).output();
    let tracked = git(&["ls-files".as_ref(), "--error-unmatch".as_ref(), "--".as_ref(), name]);
    if !tracked.is_ok_and(|o| o.status.success()) {
        return false;
    }
    match git(&["status".as_ref(), "--porcelain".as_ref(), "--".as_ref(), name]) {
        Ok(o) => o.status.success() && o.stdout.is_empty(),
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glob_arguments_are_expanded_when_asked() {
        let dir = std::env::temp_dir().join(format!("larktools-run-glob-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for (f, c) in [
            (".larktools/commands/up.star", "def main(ctx, docs):\n    for d in docs:\n        d.propose(d.text.upper())\n"),
            ("docs/a.md", "a\n"),
            ("docs/b.md", "b\n"),
            ("docs/c.txt", "c\n"),
        ] {
            let p = dir.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, c).unwrap();
        }
        let request = |documents: &[&str], expand_globs| Request {
            cwd: dir.join("docs"),
            home: None,
            larktools_path: None,
            command: "up".into(),
            options: Vec::new(),
            documents: documents.iter().map(|d| (*d).to_owned()).collect(),
            level: 1,
            mode: Mode::Apply,
            partial: false,
            bak: Some(false),
            now: Time::now(),
            expand_globs,
            aliases: true,
        };
        let run = |req: &Request| {
            let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
            let mut stdin = std::io::empty();
            let mut io = Io { stdin: &mut stdin, stdout: &mut stdout, stderr: &mut stderr };
            let report = run_report(req, &mut io);
            (report, String::from_utf8_lossy(&stderr).into_owned())
        };
        // Not expanded (as on Unix, where the shell has expanded already): a file named `*.md`.
        let (report, stderr) = run(&request(&["*.md"], false));
        assert_eq!(report.code, exit::FILE, "{stderr}");
        let (report, stderr) = run(&request(&["*.md"], true));
        assert_eq!(report.code, exit::OK, "{stderr}");
        assert_eq!(report.changed, ["a.md", "b.md"]);
        assert_eq!(std::fs::read_to_string(dir.join("docs/b.md")).unwrap(), "B\n");
        assert_eq!(std::fs::read_to_string(dir.join("docs/c.txt")).unwrap(), "c\n");
        let (report, stderr) = run(&request(&["*.md", "a.md"], true));
        assert_eq!(report.code, exit::USAGE);
        assert!(stderr.contains("a.md: named twice"), "{stderr}");
        let (report, stderr) = run(&request(&["*.rs"], true));
        assert_eq!(report.code, exit::USAGE);
        assert!(stderr.contains("*.rs: no matches"), "{stderr}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
