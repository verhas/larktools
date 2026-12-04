//! The state of one run of a command: what the script was given and what it did with it.
//!
//! Script objects (`ctx`, documents, files) hold an `Arc<RunState>`; everything they change is behind
//! one mutex, so the objects are plain Starlark values that can be shared and frozen.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard};

use crate::fs::{ProjectPath, Sandbox};
use crate::time::Time;

/// The script API version (`ctx.api`, D52).
pub const API_VERSION: i32 = 2;

/// A script option as given on the command line (D18).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OptValue {
    /// `--name=value`
    Value(String),
    /// bare `--name`
    Flag,
}

/// A document's line ending convention (D43).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Newline {
    Lf,
    CrLf,
    Mixed,
}

/// A document as read, before the script sees it.
#[derive(Debug, Clone)]
pub struct DocInput {
    /// As the user wrote it (`docs/a.md`, `-`).
    pub display: String,
    /// Root-relative path; `None` for stdin.
    pub root_path: Option<ProjectPath>,
    /// Directory that relative paths resolve against.
    pub dir: ProjectPath,
    pub bytes: Arc<Vec<u8>>,
    /// What `time_generated` returned (D62).
    pub time: Option<Time>,
}

/// Facts about raw content: text form, BOM, line endings (D43).
#[derive(Debug, Clone)]
pub struct Content {
    /// Normalised text, `None` if not UTF-8.
    pub text: Option<String>,
    pub bom: bool,
    pub newline: Newline,
}

impl Content {
    pub fn of(bytes: &[u8]) -> Content {
        let bom = bytes.starts_with(b"\xEF\xBB\xBF");
        let body = if bom { &bytes[3..] } else { bytes };
        let crlf = body.windows(2).filter(|w| w == b"\r\n").count();
        let lf = body.iter().filter(|&&b| b == b'\n').count();
        let newline = if crlf == 0 {
            Newline::Lf
        } else if crlf == lf {
            Newline::CrLf
        } else {
            Newline::Mixed
        };
        let text = std::str::from_utf8(body).ok().map(|t| match newline {
            Newline::CrLf => t.replace("\r\n", "\n"),
            _ => t.to_owned(),
        });
        Content { text, bom, newline }
    }

    /// The bytes to write for a `str` proposal: the document's convention restored.
    pub fn encode(&self, text: &str) -> Vec<u8> {
        let mut out = Vec::with_capacity(text.len() + 3);
        if self.bom {
            out.extend_from_slice(b"\xEF\xBB\xBF");
        }
        match self.newline {
            Newline::CrLf => out.extend_from_slice(text.replace('\n', "\r\n").as_bytes()),
            _ => out.extend_from_slice(text.as_bytes()),
        }
        out
    }
}

/// How a document ended (D44, D56).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Open,
    /// The bytes to write.
    Proposed(Vec<u8>),
    Checked,
    Failed,
}

impl Outcome {
    pub fn name(&self) -> &'static str {
        match self {
            Outcome::Open => "open",
            Outcome::Proposed(_) => "proposed",
            Outcome::Checked => "checked",
            Outcome::Failed => "failed",
        }
    }
}

/// A warning or error a script reported.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    /// The document it is about, if any.
    pub doc: Option<usize>,
    /// The file it is about, as displayed; `None` for `ctx.warn` / `ctx.error`.
    pub file: Option<String>,
    pub line: Option<i32>,
    pub error: bool,
    pub text: String,
}

impl Message {
    /// `path:line: warning: message`, the format editors link to (D36).
    pub fn render(&self) -> String {
        let kind = if self.error { "error" } else { "warning" };
        match (&self.file, self.line) {
            (Some(f), Some(l)) => format!("{f}:{l}: {kind}: {}", self.text),
            (Some(f), None) => format!("{f}: {kind}: {}", self.text),
            (None, _) => format!("{kind}: {}", self.text),
        }
    }
}

/// What part of a run is executing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// `time_generated(ctx, doc)` before `main` (D62): documents cannot be finished.
    TimeGenerated,
    Main,
}

/// The fixed inputs of a run.
pub struct RunState {
    pub command: String,
    pub level: u8,
    pub now: Time,
    pub phase: Phase,
    pub docs: Vec<DocInput>,
    pub contents: Vec<Content>,
    pub options: BTreeMap<String, OptValue>,
    pub sandbox: Arc<Sandbox>,
    /// Components of the project root's absolute path, for `//../<root name>/` (D34).
    pub root_components: Vec<String>,
    m: Mutex<Mutable>,
}

/// What the script changes while it runs.
#[derive(Debug, Default)]
pub struct Mutable {
    pub outcomes: Vec<Outcome>,
    /// Documents with `doc.error` called on them: they end as failed (D56).
    pub doc_errors: BTreeSet<usize>,
    pub messages: Vec<Message>,
    /// Options the script asked for (D45).
    pub asked: BTreeSet<String>,
    /// `ctx.options` was read: every option counts as asked for (D66).
    pub all_asked: bool,
    /// `ctx.now` was read (D63).
    pub now_read: bool,
    /// `ctx.error`, or an error about a file that is not a document, was reported (D57).
    pub run_error: bool,
    /// What `ctx.output` wrote (D78).
    pub output: String,
}

impl std::fmt::Debug for RunState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RunState").field("command", &self.command).field("docs", &self.docs.len()).finish_non_exhaustive()
    }
}

impl RunState {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        command: String,
        level: u8,
        now: Time,
        phase: Phase,
        docs: Vec<DocInput>,
        options: BTreeMap<String, OptValue>,
        sandbox: Arc<Sandbox>,
        root_components: Vec<String>,
    ) -> Arc<Self> {
        let contents = docs.iter().map(|d| Content::of(&d.bytes)).collect();
        let outcomes = vec![Outcome::Open; docs.len()];
        Arc::new(RunState {
            command,
            level,
            now,
            phase,
            docs,
            contents,
            options,
            sandbox,
            root_components,
            m: Mutex::new(Mutable { outcomes, ..Mutable::default() }),
        })
    }

    pub fn lock(&self) -> MutexGuard<'_, Mutable> {
        self.m.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Fails unless the granted level is at least `level` (D12).
    pub fn need_level(&self, level: u8, what: &str) -> anyhow::Result<()> {
        if self.level < level {
            anyhow::bail!("`{}` needs -a{level} ({what}); rerun with -a{level}", self.command);
        }
        Ok(())
    }

    /// Resolves a path a script names: `//` from the project root, anything else from `dir`. After
    /// lexical normalisation the path must lie inside the root; `//../<root name>/x` is allowed (D34).
    pub fn resolve(&self, dir: &ProjectPath, spec: &str) -> anyhow::Result<ProjectPath> {
        if spec.contains('\n') || spec.chars().count() > 1024 {
            anyhow::bail!("expected a path, got text ({} characters)", spec.chars().count());
        }
        if spec.is_empty() {
            anyhow::bail!("empty path");
        }
        let spec = spec.replace('\\', "/");
        let mut parts: Vec<String> = self.root_components.clone();
        let rest = match spec.strip_prefix("//") {
            Some(r) => r.to_owned(),
            None => {
                if spec.starts_with('/') {
                    anyhow::bail!("{spec}: absolute paths are not allowed; use // for the project root");
                }
                parts.extend(dir.components().map(str::to_owned));
                spec.clone()
            }
        };
        for part in rest.split('/') {
            match part {
                "" | "." => {}
                ".." => {
                    if parts.pop().is_none() {
                        anyhow::bail!("{spec}: leaves the project root");
                    }
                }
                p => parts.push(p.to_owned()),
            }
        }
        let n = self.root_components.len();
        if parts.len() < n || parts[..n] != self.root_components[..] {
            anyhow::bail!("{spec}: leaves the project root");
        }
        Ok(ProjectPath::new(&parts[n..].join("/"))?)
    }

    /// Reads a project file for a script (levels 2 and 3): secrets, ignored files and targets outside
    /// the root do not exist (D5, spec §6.2).
    pub fn read_project_file(&self, path: &ProjectPath) -> Option<Vec<u8>> {
        self.sandbox.read(path).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_normalisation() {
        let c = Content::of(b"\xEF\xBB\xBFa\r\nb\r\n");
        assert!(c.bom);
        assert_eq!(c.newline, Newline::CrLf);
        assert_eq!(c.text.as_deref(), Some("a\nb\n"));
        assert_eq!(c.encode("a\nc\n"), b"\xEF\xBB\xBFa\r\nc\r\n");
        let mixed = Content::of(b"a\r\nb\n");
        assert_eq!(mixed.newline, Newline::Mixed);
        assert_eq!(mixed.text.as_deref(), Some("a\r\nb\n"));
        assert_eq!(Content::of(b"\xff").text, None);
    }
}
