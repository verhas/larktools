//! Finding commands and libraries: scopes, packages, `load()` (spec §4).

use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt;
use std::path::{Component, Path, PathBuf};

use starlark::environment::{FrozenModule, Globals, Module};
use starlark::eval::{Evaluator, FileLoader};
use starlark::values::OwnedFrozenValue;

use crate::lang;

/// A directory holding commands (spec §2, §4.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scope {
    pub dir: PathBuf,
    /// `project`, `path`, `user`.
    pub label: &'static str,
}

/// Where to look for scopes.
#[derive(Debug, Clone, Default)]
pub struct Environment {
    /// The project root.
    pub root: PathBuf,
    /// The user's home directory (`~/.larktools`).
    pub home: Option<PathBuf>,
    /// `LARKTOOLS_PATH`.
    pub larktools_path: Option<std::ffi::OsString>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LookupError {
    /// A malformed command or package name.
    BadName(String),
    /// `installed_any`: whether any scope has a command at all; without one the user is new (D77).
    Unknown { name: String, searched: Vec<PathBuf>, installed_any: bool },
    Ambiguous { name: String, candidates: Vec<String> },
    /// `config.toml` cannot be read.
    Config(String),
    /// A package listed in a `config.toml` but not checked out (D68).
    NotInstalled(String, &'static str),
}

impl fmt::Display for LookupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LookupError::BadName(n) => write!(f, "{n:?} is not a command name ({NAME_RULE}; or package::command)"),
            LookupError::Unknown { name, searched, installed_any } => {
                write!(f, "unknown command `{name}`; searched ")?;
                if searched.is_empty() {
                    write!(f, "nothing: no .larktools directory in the project or the home directory")?;
                } else {
                    let dirs: Vec<String> = searched.iter().map(|d| d.display().to_string()).collect();
                    write!(f, "{}", dirs.join(", "))?;
                }
                if *installed_any {
                    write!(f, "\n`larktools -l` lists the installed commands; install more from a git repository with\n  larktools -i <git-url>")
                } else {
                    write!(f, "\n{}", starter_hint())
                }
            }
            LookupError::Ambiguous { name, candidates } => {
                write!(f, "`{name}` is ambiguous; use one of: {}", candidates.join(", "))
            }
            LookupError::Config(m) => f.write_str(m),
            LookupError::NotInstalled(p, cmd) => write!(f, "package `{p}` is not installed: run {cmd}"),
        }
    }
}

impl std::error::Error for LookupError {}

/// The package suggested to a new user, one with no command installed in any scope (D77).
/// larktools knows nothing about its commands; it only names where to start.
pub const STARTER_PACKAGE: &str = "https://github.com/verhas/larktools-markdown";

/// What larktools says when no command is installed (unknown command, `-l`).
pub fn starter_hint() -> String {
    format!(
        "no commands are installed yet. To start, install the Markdown commands:\n  larktools -i {STARTER_PACKAGE}\nor write your own as .larktools/commands/<name>.star"
    )
}

/// The rule for names, as messages give it (spec §4.2, D72).
pub const NAME_RULE: &str = "lowercase letters, digits, `_` and `-`, starting with a letter, a digit or `_`; \
`__` only at the start or the end";

/// Whether `name` is a valid command name (spec §4.2, D72): `[a-z0-9_-]`, with at least one letter
/// or digit, starting with a letter, a digit or `_`, and with `__` only in the leading or trailing
/// run of `_`. The MCP tool name `pkg__ft` of `pkg::ft` then names one command only.
pub fn valid_name(name: &str) -> bool {
    let core = name.trim_matches('_');
    core.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
        && core.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
        && !core.contains("__")
}

/// Whether `name` is a valid package name: a command name that does not end with `_`, since
/// `pkg_::_ft` and `pkg::__ft` would otherwise both be the MCP tool `pkg____ft` (D72).
pub fn valid_package(name: &str) -> bool {
    valid_name(name) && !name.ends_with('_')
}

/// The search path entries of a scope's `config.toml` (spec §4.3, §8.4).
fn config_path(scope_dir: &Path, home: Option<&Path>) -> Result<Vec<PathBuf>, LookupError> {
    let file = scope_dir.join("config.toml");
    let Ok(text) = std::fs::read_to_string(&file) else { return Ok(Vec::new()) };
    let value: toml::Table = toml::from_str(&text).map_err(|e| LookupError::Config(format!("{}: {e}", file.display())))?;
    let Some(path) = value.get("path") else { return Ok(Vec::new()) };
    let items = path
        .as_array()
        .ok_or_else(|| LookupError::Config(format!("{}: `path` must be a list of directories", file.display())))?;
    let mut out = Vec::new();
    for item in items {
        let s = item
            .as_str()
            .ok_or_else(|| LookupError::Config(format!("{}: `path` entries must be strings", file.display())))?;
        let p = match (s.strip_prefix("~/"), home) {
            (Some(rest), Some(h)) => h.join(rest),
            _ => scope_dir.join(s),
        };
        out.push(p);
    }
    Ok(out)
}

/// The scopes in lookup order: project, `LARKTOOLS_PATH`, `path` from the configs, user (spec §2, §4.3).
pub fn scopes(env: &Environment) -> Result<Vec<Scope>, LookupError> {
    let project = env.root.join(".larktools");
    let user = env.home.as_ref().map(|h| h.join(".larktools"));
    let mut found: Vec<Scope> = Vec::new();
    let add = |dir: PathBuf, label: &'static str, found: &mut Vec<Scope>| {
        if !dir.is_dir() {
            return;
        }
        let canon = dir.canonicalize().unwrap_or(dir);
        if !found.iter().any(|s| s.dir == canon) {
            found.push(Scope { dir: canon, label });
        }
    };
    add(project.clone(), "project", &mut found);
    if let Some(p) = &env.larktools_path {
        for dir in std::env::split_paths(p) {
            if !dir.as_os_str().is_empty() {
                add(dir, "path", &mut found);
            }
        }
    }
    for config_dir in [Some(project), user.clone()].into_iter().flatten() {
        for dir in config_path(&config_dir, env.home.as_deref())? {
            add(dir, "path", &mut found);
        }
    }
    if let Some(u) = user {
        add(u, "user", &mut found);
    }
    Ok(found)
}

/// A command found in a scope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandRef {
    /// As invoked: `number`, `markdown::ft`.
    pub name: String,
    pub file: PathBuf,
    /// The scope it was found in.
    pub scope: Scope,
}

fn packages(scope: &Scope) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    if let Ok(entries) = std::fs::read_dir(scope.dir.join("installed")) {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if e.path().is_dir() && valid_package(&name) {
                out.push((name, e.path()));
            }
        }
    }
    out.sort();
    out
}

/// The command that installs `package` when a config lists it but its checkout is missing (D68).
fn install_hint(scopes: &[Scope], package: &str) -> Option<&'static str> {
    let s = scopes.iter().find(|s| crate::packages::listed(&s.dir, package))?;
    Some(if s.label == "project" { "larktools -i" } else { "larktools -g -i" })
}

/// Finds a command by name (spec §4.2).
pub fn find_command(scopes: &[Scope], name: &str) -> Result<CommandRef, LookupError> {
    let (package, command) = match name.split_once("::") {
        Some((p, c)) => (Some(p), c),
        None => (None, name),
    };
    if !valid_name(command) || package.is_some_and(|p| !valid_package(p)) {
        return Err(LookupError::BadName(name.to_owned()));
    }
    let file_name = format!("{command}.star");
    for scope in scopes {
        match package {
            Some(p) => {
                let file = scope.dir.join("installed").join(p).join("commands").join(&file_name);
                if file.is_file() {
                    return Ok(CommandRef { name: name.to_owned(), file, scope: scope.clone() });
                }
            }
            None => {
                let own = scope.dir.join("commands").join(&file_name);
                if own.is_file() {
                    return Ok(CommandRef { name: name.to_owned(), file: own, scope: scope.clone() });
                }
                let hits: Vec<(String, PathBuf)> = packages(scope)
                    .into_iter()
                    .map(|(p, dir)| (p, dir.join("commands").join(&file_name)))
                    .filter(|(_, f)| f.is_file())
                    .collect();
                match hits.len() {
                    0 => {}
                    1 => {
                        let (p, file) = hits.into_iter().next().expect("one hit");
                        return Ok(CommandRef { name: format!("{p}::{command}"), file, scope: scope.clone() });
                    }
                    _ => {
                        return Err(LookupError::Ambiguous {
                            name: name.to_owned(),
                            candidates: hits.iter().map(|(p, _)| format!("{p}::{command}")).collect(),
                        });
                    }
                }
            }
        }
    }
    if let Some(p) = package
        && let Some(cmd) = install_hint(scopes, p)
    {
        return Err(LookupError::NotInstalled(p.to_owned(), cmd));
    }
    Err(LookupError::Unknown {
        name: name.to_owned(),
        searched: scopes.iter().map(|s| s.dir.clone()).collect(),
        installed_any: !list_commands(scopes).is_empty(),
    })
}

/// Every command in every scope, in lookup order: `(name, scope label, file)`. A name already listed
/// from an earlier scope is shadowed and left out.
pub fn list_commands(scopes: &[Scope]) -> Vec<(String, &'static str, PathBuf)> {
    let mut out: Vec<(String, &'static str, PathBuf)> = Vec::new();
    let star_files = |dir: PathBuf| -> Vec<(String, PathBuf)> {
        let mut v: Vec<(String, PathBuf)> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                let stem = name.strip_suffix(".star")?.to_owned();
                valid_name(&stem).then(|| (stem, e.path()))
            })
            .collect();
        v.sort();
        v
    };
    for scope in scopes {
        for (name, file) in star_files(scope.dir.join("commands")) {
            if !out.iter().any(|(n, _, _)| *n == name) {
                out.push((name, scope.label, file));
            }
        }
        for (p, dir) in packages(scope) {
            for (name, file) in star_files(dir.join("commands")) {
                let q = format!("{p}::{name}");
                if !out.iter().any(|(n, _, _)| *n == q) {
                    out.push((q, scope.label, file));
                }
            }
        }
    }
    out
}

/// The module docstring of a script, if it starts with one (spec §4.5).
pub fn docstring(source: &str) -> Option<String> {
    let mut rest = source.trim_start_matches('\u{feff}');
    loop {
        rest = rest.trim_start();
        if rest.starts_with('#') {
            rest = rest.split_once('\n').map_or("", |(_, r)| r);
        } else {
            break;
        }
    }
    let rest = rest.strip_prefix('r').unwrap_or(rest);
    for quote in ["\"\"\"", "'''", "\"", "'"] {
        if let Some(body) = rest.strip_prefix(quote) {
            let end = body.find(quote)?;
            let raw = &body[..end];
            if quote.len() == 1 && raw.contains('\n') {
                return None;
            }
            return Some(raw.replace("\\\\", "\\").replace("\\\"", "\""));
        }
    }
    None
}

/// The package directory a file belongs to: `<scope>/installed/<package>`.
fn package_dir(file: &Path) -> Option<PathBuf> {
    let comps: Vec<Component> = file.components().collect();
    let i = comps.iter().rposition(|c| c.as_os_str() == "installed")?;
    if i + 1 >= comps.len() {
        return None;
    }
    Some(comps[..=i + 1].iter().collect())
}

/// Lexically normalised path (`.` and `..` removed).
fn normalize(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

/// Resolves `load(spec)` from the script `from` (spec §4.4, D69).
pub fn resolve_library(scopes: &[Scope], from: &Path, spec: &str) -> Result<PathBuf, String> {
    if !spec.ends_with(".star") {
        return Err(format!("load(\"{spec}\"): libraries are .star files"));
    }
    if spec.starts_with("./") || spec.starts_with("../") {
        let path = normalize(&from.parent().unwrap_or(Path::new(".")).join(spec));
        return if path.is_file() { Ok(path) } else { Err(format!("load(\"{spec}\"): no such file {}", path.display())) };
    }
    if let Some((package, lib)) = spec.split_once("::") {
        if !valid_package(package) {
            return Err(format!("load(\"{spec}\"): {package:?} is not a package name"));
        }
        let mut installed = false;
        for scope in scopes {
            let dir = scope.dir.join("installed").join(package);
            if dir.is_dir() {
                installed = true;
                let file = dir.join("lib").join(lib);
                if file.is_file() {
                    return Ok(file);
                }
            }
        }
        let who = from.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        return Err(if installed {
            format!("load(\"{spec}\"): package `{package}` has no lib/{lib}")
        } else if let Some(cmd) = install_hint(scopes, package) {
            format!("`{who}` loads `{spec}`, but package `{package}` is not installed: run {cmd}")
        } else {
            format!("`{who}` loads `{spec}`, but package `{package}` is not installed")
        });
    }
    if spec.contains('/') {
        return Err(format!("load(\"{spec}\"): name a library in lib/ (\"x.star\"), a package's (\"pkg::x.star\"), or a relative path (\"./x.star\")"));
    }
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(p) = package_dir(from) {
        dirs.push(p.join("lib"));
    }
    dirs.extend(scopes.iter().map(|s| s.dir.join("lib")));
    for dir in &dirs {
        let file = dir.join(spec);
        if file.is_file() {
            return Ok(file);
        }
    }
    let searched: Vec<String> = dirs.iter().map(|d| d.display().to_string()).collect();
    Err(format!("load(\"{spec}\"): not found in {}", searched.join(", ")))
}

/// Loads and caches libraries for one larktools invocation.
pub struct Libraries<'a> {
    scopes: &'a [Scope],
    globals: &'a Globals,
    cache: RefCell<HashMap<PathBuf, FrozenModule>>,
    loading: RefCell<Vec<PathBuf>>,
    verified: RefCell<Vec<PathBuf>>,
}

impl<'a> Libraries<'a> {
    pub fn new(scopes: &'a [Scope], globals: &'a Globals) -> Self {
        Libraries { scopes, globals, cache: RefCell::new(HashMap::new()), loading: RefCell::new(Vec::new()), verified: RefCell::new(Vec::new()) }
    }

    /// The loader for code in the file `from`.
    pub fn loader_for(&'a self, from: PathBuf) -> Scoped<'a> {
        Scoped { libraries: self, from }
    }

    /// Refuses code from a package checkout that is not exactly as installed (D70); once per package.
    fn verify(&self, file: &Path) -> Result<(), String> {
        let Some(dir) = package_dir(file) else { return Ok(()) };
        if self.verified.borrow().contains(&dir) {
            return Ok(());
        }
        crate::packages::verify(&dir, self.scopes)?;
        self.verified.borrow_mut().push(dir);
        Ok(())
    }

    fn load_path(&self, path: PathBuf) -> Result<FrozenModule, String> {
        if let Some(m) = self.cache.borrow().get(&path) {
            return Ok(m.clone());
        }
        self.verify(&path)?;
        if self.loading.borrow().contains(&path) {
            let mut chain: Vec<String> = self.loading.borrow().iter().map(|p| p.display().to_string()).collect();
            chain.push(path.display().to_string());
            return Err(format!("load cycle: {}", chain.join(" -> ")));
        }
        let source = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let ast = lang::parse(&path.display().to_string(), &source).map_err(|e| e.message)?;
        self.loading.borrow_mut().push(path.clone());
        let scoped = self.loader_for(path.clone());
        let result = Module::with_temp_heap(|module| {
            {
                let mut eval = Evaluator::new(&module);
                eval.set_loader(&scoped);
                eval.eval_module(ast, self.globals)?;
            }
            Ok::<_, starlark::Error>(module.freeze()?)
        });
        self.loading.borrow_mut().pop();
        let frozen = result.map_err(|e| e.to_string())?;
        self.cache.borrow_mut().insert(path, frozen.clone());
        Ok(frozen)
    }
}

/// A [`FileLoader`] for one script file.
pub struct Scoped<'a> {
    libraries: &'a Libraries<'a>,
    from: PathBuf,
}

impl FileLoader for Scoped<'_> {
    fn load(&self, spec: &str) -> starlark::Result<FrozenModule> {
        let err = |e: String| starlark::Error::new_other(anyhow::anyhow!(e));
        let path = resolve_library(self.libraries.scopes, &self.from, spec).map_err(err)?;
        self.libraries.load_path(path).map_err(err)
    }
}

/// A command, evaluated and ready to run.
pub struct LoadedCommand {
    pub name: String,
    pub file: PathBuf,
    /// The evaluated module; it has `main`.
    pub module: FrozenModule,
    /// Whether it has `time_generated(ctx, doc)`, defined or loaded (D62).
    pub time_generated: bool,
}

/// Evaluates a command's file. Errors are Starlark messages (exit 2).
pub fn load_command(cmd: &CommandRef, libraries: &Libraries) -> Result<LoadedCommand, String> {
    libraries.verify(&cmd.file)?;
    let source = std::fs::read_to_string(&cmd.file).map_err(|e| format!("{}: {e}", cmd.file.display()))?;
    let ast = lang::parse(&cmd.file.display().to_string(), &source).map_err(|e| e.message)?;
    let scoped = libraries.loader_for(cmd.file.clone());
    let frozen = Module::with_temp_heap(|module| {
        {
            let mut eval = Evaluator::new(&module);
            eval.set_loader(&scoped);
            eval.eval_module(ast, libraries.globals)?;
        }
        Ok::<_, starlark::Error>(module.freeze()?)
    })
    .map_err(|e| e.to_string())?;
    let function = |name: &str| -> Result<Option<OwnedFrozenValue>, String> {
        match frozen.get(name) {
            Ok(v) if v.value().get_type() == "function" => Ok(Some(v)),
            Ok(v) => Err(format!("{}: `{name}` must be a function, not {}", cmd.file.display(), v.value().get_type())),
            Err(_) => Ok(None),
        }
    };
    function("main")?.ok_or_else(|| format!("{}: no `def main(ctx, docs)`", cmd.file.display()))?;
    let time_generated = function("time_generated")?.is_some();
    Ok(LoadedCommand { name: cmd.name.clone(), file: cmd.file.clone(), module: frozen, time_generated })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(files: &[(&str, &str)]) -> PathBuf {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "larktools-lookup-{}-{}",
            std::process::id(),
            N.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        for (p, c) in files {
            let f = dir.join(p);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, c).unwrap();
        }
        dir.canonicalize().unwrap()
    }

    #[test]
    fn names() {
        assert!(valid_name("align-tables"));
        assert!(valid_name("x_1"));
        assert!(!valid_name("Big"));
        assert!(!valid_name("-x"));
        assert!(!valid_name(""));
        assert!(valid_name("__x__") && valid_name("_x") && valid_name("x_") && valid_name("a_b-c"));
        assert!(!valid_name("a__b") && !valid_name("_a__b") && !valid_name("a___b"));
        assert!(!valid_name("__") && !valid_name("_-x") && !valid_name("-"));
        assert!(valid_package("__md") && valid_package("md-") && !valid_package("md_") && !valid_package("md__"));
    }

    #[test]
    fn scopes_commands_and_packages() {
        let root = tree(&[
            ("proj/.larktools/commands/ft.star", ""),
            ("proj/.larktools/installed/md/commands/toc.star", ""),
            ("proj/.larktools/installed/md/commands/ft.star", ""),
            ("proj/.larktools/installed/other/commands/toc.star", ""),
            ("proj/.larktools/installed/md/lib/m.star", ""),
            ("proj/.larktools/lib/m.star", ""),
            ("proj/.larktools/lib/n.star", ""),
            ("proj/.larktools/config.toml", "path = [\"../../extra\"]\n"),
            ("extra/commands/only.star", ""),
            ("home/.larktools/commands/ft.star", ""),
            ("home/.larktools/commands/mine.star", ""),
        ]);
        let env = Environment { root: root.join("proj"), home: Some(root.join("home")), larktools_path: None };
        let s = scopes(&env).unwrap();
        let labels: Vec<&str> = s.iter().map(|s| s.label).collect();
        assert_eq!(labels, ["project", "path", "user"]);
        assert_eq!(find_command(&s, "ft").unwrap().scope.label, "project");
        assert_eq!(find_command(&s, "mine").unwrap().scope.label, "user");
        assert_eq!(find_command(&s, "only").unwrap().scope.label, "path");
        assert_eq!(find_command(&s, "md::toc").unwrap().name, "md::toc");
        assert!(matches!(find_command(&s, "toc"), Err(LookupError::Ambiguous { .. })));
        assert!(matches!(find_command(&s, "nope"), Err(LookupError::Unknown { .. })));
        assert!(matches!(find_command(&s, "Bad"), Err(LookupError::BadName(_))));

        let pkg_cmd = root.join("proj/.larktools/installed/md/commands/toc.star");
        assert_eq!(resolve_library(&s, &pkg_cmd, "m.star").unwrap(), root.join("proj/.larktools/installed/md/lib/m.star"));
        assert_eq!(resolve_library(&s, &pkg_cmd, "n.star").unwrap(), root.join("proj/.larktools/lib/n.star"));
        let own = root.join("proj/.larktools/commands/ft.star");
        assert_eq!(resolve_library(&s, &own, "m.star").unwrap(), root.join("proj/.larktools/lib/m.star"));
        assert_eq!(resolve_library(&s, &own, "md::m.star").unwrap(), root.join("proj/.larktools/installed/md/lib/m.star"));
        assert_eq!(resolve_library(&s, &own, "../lib/n.star").unwrap(), root.join("proj/.larktools/lib/n.star"));
        let missing = resolve_library(&s, &own, "zz::m.star").unwrap_err();
        assert_eq!(missing, "`ft` loads `zz::m.star`, but package `zz` is not installed");
        assert!(resolve_library(&s, &own, "x.json").is_err());

        let listed: Vec<String> = list_commands(&s).into_iter().map(|(n, _, _)| n).collect();
        assert_eq!(listed, ["ft", "md::ft", "md::toc", "other::toc", "only", "mine"]);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn docstrings() {
        assert_eq!(docstring("\"\"\"Number headings.\n\nMore.\n\"\"\"\ndef main(ctx, docs): pass\n").as_deref(), Some("Number headings.\n\nMore.\n"));
        assert_eq!(docstring("def main(ctx, docs): pass\n"), None);
    }
}
