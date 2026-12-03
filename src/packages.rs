//! Packages: `-i`, `-u`, `--uninstall` (spec §8, D28, D39, D68, D69).
//!
//! A package is a git repository laid out like a scope (`commands/`, `lib/`), cloned with the `git`
//! command into `<scope>/installed/<name>`. The scope's `config.toml` records what to install:
//!
//! ```toml
//! [packages.markdown]
//! url = "git@github.com:verhas/larktools-markdown.git"
//! branch = "main"      # follows the branch; or tag = "v1.2"; neither: pinned to `hash`
//! hash = "4f2c…"       # the checked-out commit
//! blake3 = "9a1e…"     # fingerprint of the checked-out files, for the check without git (D71)
//! develop = true       # optional, project scope only: the package's developer edits it in place (D70)
//! nogit = true         # optional, with develop: the developer's files are not a git clone
//! verify = false       # optional: no check for this package (D71); also top level, for all
//! ```
//!
//! larktools fetches only when asked to, by these commands. A checkout is used only as installed:
//! a checkout with local changes, or at another commit than `hash`, is refused unless `develop = true`
//! ([`verify`], D70).

use std::fmt;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

use toml_edit::{DocumentMut, Item, Table, value};

use crate::exit;
use crate::lookup::{NAME_RULE, Scope, valid_package};

/// What a package follows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Track {
    /// Follows the branch: `-u` moves to its newest commit.
    Branch(String),
    /// Pinned to a tag.
    Tag(String),
    /// Pinned to a commit hash.
    Hash(String),
}

impl fmt::Display for Track {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Track::Branch(b) => write!(f, "branch {b}"),
            Track::Tag(t) => write!(f, "tag {t}"),
            Track::Hash(c) => write!(f, "hash {}", short(c)),
        }
    }
}

/// One `[packages.<name>]` entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub url: String,
    pub track: Track,
    /// The checked-out commit.
    pub hash: String,
    /// The package's developer edits the checkout in place (D70).
    pub develop: bool,
    /// With `develop`: the package directory need not be a git clone.
    pub nogit: bool,
    /// `verify = false` switches the check off for this package (D71).
    pub verify: bool,
    /// The recorded fingerprint of the checkout ([`fingerprint`]), empty if none.
    pub blake3: String,
}

/// A package operation.
#[derive(Debug, Clone)]
pub enum Op {
    Install { url: String, name: Option<String>, track: Option<Track> },
    /// `-i` without a URL: install what the config lists and is missing, at the recorded commits.
    InstallListed,
    Update { names: Vec<String>, track: Option<Track> },
    Uninstall { name: String },
}

/// An error with its exit code.
#[derive(Debug)]
pub struct PkgError {
    pub code: u8,
    pub message: String,
}

fn usage(message: impl Into<String>) -> PkgError {
    PkgError { code: exit::USAGE, message: message.into() }
}

fn file_error(message: impl Into<String>) -> PkgError {
    PkgError { code: exit::FILE, message: message.into() }
}

fn short(commit: &str) -> &str {
    &commit[..commit.len().min(10)]
}

/// The package name from a URL: its last path segment without `.git`.
pub fn name_from_url(url: &str) -> Option<String> {
    let trimmed = url.trim_end_matches('/');
    let last = trimmed.rsplit(['/', ':', '\\']).next()?;
    let name = last.strip_suffix(".git").unwrap_or(last);
    (!name.is_empty()).then(|| name.to_owned())
}

// ---------------------------------------------------------------------------------------------------
// config.toml
// ---------------------------------------------------------------------------------------------------

fn config_file(scope: &Path) -> PathBuf {
    scope.join("config.toml")
}

fn load_config(scope: &Path) -> Result<DocumentMut, PkgError> {
    let file = config_file(scope);
    match std::fs::read_to_string(&file) {
        Ok(text) => text.parse::<DocumentMut>().map_err(|e| usage(format!("{}: {e}", file.display()))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(DocumentMut::new()),
        Err(e) => Err(file_error(format!("{}: {e}", file.display()))),
    }
}

fn save_config(scope: &Path, doc: &DocumentMut) -> Result<(), PkgError> {
    let file = config_file(scope);
    std::fs::write(&file, doc.to_string()).map_err(|e| file_error(format!("{}: {e}", file.display())))
}

/// The package entries of a config, in file order.
pub fn entries(doc: &DocumentMut) -> Result<Vec<Entry>, String> {
    let Some(packages) = doc.get("packages") else { return Ok(Vec::new()) };
    let table = packages.as_table_like().ok_or("`packages` must be a table")?;
    let mut out = Vec::new();
    for (name, item) in table.iter() {
        if !valid_package(name) {
            return Err(format!("packages.{name}: not a package name ({NAME_RULE}; not ending with `_`)"));
        }
        let t = item.as_table_like().ok_or_else(|| format!("packages.{name} must be a table"))?;
        let get = |k: &str| t.get(k).and_then(|v| v.as_str()).map(str::to_owned);
        let url = get("url").ok_or_else(|| format!("packages.{name}: no url"))?;
        let hash = get("hash").unwrap_or_default();
        let flag = |k: &str, default: bool| -> Result<bool, String> {
            match t.get(k) {
                None => Ok(default),
                Some(v) => v.as_bool().ok_or_else(|| format!("packages.{name}: `{k}` must be true or false")),
            }
        };
        let (develop, nogit, verify) = (flag("develop", false)?, flag("nogit", false)?, flag("verify", true)?);
        let blake3 = get("blake3").unwrap_or_default();
        if nogit && !develop {
            return Err(format!("packages.{name}: `nogit = true` is allowed only together with `develop = true`"));
        }
        let track = match (get("branch"), get("tag")) {
            (Some(b), None) => Track::Branch(b),
            (None, Some(tg)) => Track::Tag(tg),
            (None, None) if !hash.is_empty() => Track::Hash(hash.clone()),
            (None, None) => return Err(format!("packages.{name}: needs branch, tag or hash")),
            (Some(_), Some(_)) => return Err(format!("packages.{name}: branch and tag both given")),
        };
        out.push(Entry { name: name.to_owned(), url, track, hash, develop, nogit, verify, blake3 });
    }
    Ok(out)
}

fn put_entry(doc: &mut DocumentMut, e: &Entry) {
    if doc.get("packages").is_none() {
        let mut t = Table::new();
        t.set_implicit(true);
        doc.insert("packages", Item::Table(t));
    }
    let packages = doc["packages"].as_table_mut().expect("packages is a table");
    if !packages.get(&e.name).is_some_and(|i| i.is_table()) {
        packages.insert(&e.name, Item::Table(Table::new()));
    }
    // Updated in place: other keys (`develop`, `nogit`, `verify`), their order and comments stay.
    let t = packages[&e.name].as_table_mut().expect("a table");
    t.insert("url", value(e.url.as_str()));
    match &e.track {
        Track::Branch(b) => {
            t.remove("tag");
            t.insert("branch", value(b.as_str()));
        }
        Track::Tag(tg) => {
            t.remove("branch");
            t.insert("tag", value(tg.as_str()));
        }
        Track::Hash(_) => {
            t.remove("branch");
            t.remove("tag");
        }
    }
    t.insert("hash", value(e.hash.as_str()));
    if !e.blake3.is_empty() {
        t.insert("blake3", value(e.blake3.as_str()));
    }
}

/// `develop` and `nogit` are honoured only in a project's own `.larktools/config.toml` (D71).
fn check_flags(entry: &Entry, project: bool, scope: &Path) -> Result<(), String> {
    if !project && (entry.develop || entry.nogit) {
        return Err(format!(
            "[packages.{}] of {}: `develop` and `nogit` are allowed only in a project's .larktools/config.toml; \
             develop a package installed in a project",
            entry.name,
            config_file(scope).display()
        ));
    }
    Ok(())
}

/// Whether a scope's config switches the check off for all packages (`verify = false`, D71).
fn switched_off(scope: &Path) -> Result<bool, String> {
    let doc = load_config(scope).map_err(|e| e.message)?;
    match doc.get("verify") {
        None => Ok(false),
        Some(v) => match v.as_bool() {
            Some(b) => Ok(!b),
            None => Err(format!("{}: `verify` must be true or false", config_file(scope).display())),
        },
    }
}

/// The fingerprint of a package directory: a blake3 hash over every file but `.git`, by relative path
/// and content (CRLF read as LF, so a Windows checkout gives the same value). Any change, a new file
/// included, changes it (D71).
pub fn fingerprint(dir: &Path) -> std::io::Result<String> {
    fn collect(root: &Path, dir: &Path, out: &mut Vec<String>) -> std::io::Result<()> {
        for e in std::fs::read_dir(dir)? {
            let e = e?;
            let path = e.path();
            if dir == root && e.file_name() == ".git" {
                continue;
            }
            if e.file_type()?.is_dir() {
                collect(root, &path, out)?;
            } else {
                let rel = path.strip_prefix(root).expect("under root");
                out.push(rel.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/"));
            }
        }
        Ok(())
    }
    let mut files = Vec::new();
    collect(dir, dir, &mut files)?;
    files.sort();
    let mut h = blake3::Hasher::new();
    for rel in files {
        let path = dir.join(&rel);
        let bytes = if std::fs::symlink_metadata(&path)?.file_type().is_symlink() {
            std::fs::read_link(&path)?.to_string_lossy().into_owned().into_bytes()
        } else {
            std::fs::read(&path)?
        };
        let mut norm = Vec::with_capacity(bytes.len());
        for (i, b) in bytes.iter().enumerate() {
            if !(*b == b'\r' && bytes.get(i + 1) == Some(&b'\n')) {
                norm.push(*b);
            }
        }
        h.update(&(rel.len() as u64).to_le_bytes());
        h.update(rel.as_bytes());
        h.update(&(norm.len() as u64).to_le_bytes());
        h.update(&norm);
    }
    Ok(h.finalize().to_hex().to_string())
}

/// Whether a scope's config lists `package` (for "run larktools -i", D68).
pub fn listed(scope: &Path, package: &str) -> bool {
    load_config(scope).ok().and_then(|d| entries(&d).ok()).is_some_and(|es| es.iter().any(|e| e.name == package))
}

// ---------------------------------------------------------------------------------------------------
// git
// ---------------------------------------------------------------------------------------------------

fn git(dir: Option<&Path>, args: &[&str]) -> Result<String, PkgError> {
    let mut cmd = Command::new("git");
    if let Some(d) = dir {
        cmd.arg("-C").arg(d);
    }
    let out = cmd
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .map_err(|e| file_error(format!("cannot run git: {e}")))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        return Err(file_error(format!("git {} failed: {err}", args.join(" "))));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

fn head(dir: &Path) -> Result<String, PkgError> {
    git(Some(dir), &["rev-parse", "HEAD"])
}

/// Checks out what `track` names, after a fetch; returns the commit.
fn checkout(dir: &Path, track: &Track) -> Result<String, PkgError> {
    match track {
        Track::Branch(b) => {
            git(Some(dir), &["fetch", "--quiet", "origin", b])?;
            git(Some(dir), &["checkout", "--quiet", "-B", b, "FETCH_HEAD"])?;
        }
        Track::Tag(t) => {
            git(Some(dir), &["fetch", "--quiet", "--tags", "origin"])?;
            git(Some(dir), &["checkout", "--quiet", "--detach", &format!("refs/tags/{t}")])?;
        }
        Track::Hash(c) => {
            if git(Some(dir), &["cat-file", "-e", &format!("{c}^{{commit}}")]).is_err() {
                git(Some(dir), &["fetch", "--quiet", "origin"])?;
            }
            git(Some(dir), &["checkout", "--quiet", "--detach", c])?;
        }
    }
    head(dir)
}

fn clone(url: &str, dir: &Path) -> Result<(), PkgError> {
    if let Some(parent) = dir.parent() {
        std::fs::create_dir_all(parent).map_err(|e| file_error(format!("{}: {e}", parent.display())))?;
    }
    let target = dir.to_string_lossy();
    git(None, &["clone", "--quiet", url, &target])?;
    Ok(())
}

/// Whether `dir` is a git clone of its own. Without this check git would answer for an enclosing
/// repository (the project, or a home directory kept in git).
fn own_clone(dir: &Path) -> bool {
    dir.join(".git").exists()
        && git(Some(dir), &["rev-parse", "--show-toplevel"])
            .ok()
            .and_then(|top| std::fs::canonicalize(top).ok())
            .is_some_and(|top| std::fs::canonicalize(dir).is_ok_and(|d| d == top))
}

/// Checks the package directory `dir` against its entry (D70). The error explains what is wrong and
/// what to do.
fn check(scope: &Path, project: bool, dir: &Path, entry: &Entry) -> Result<(), String> {
    let name = &entry.name;
    let install = if project { "larktools -i" } else { "larktools -g -i" };
    let config = config_file(scope);
    let (d, c) = (dir.display(), config.display());
    if !own_clone(dir) {
        if entry.develop && entry.nogit {
            return Ok(());
        }
        return Err(if entry.develop {
            format!(
                "package `{name}` is marked `develop = true`, but {d} is not a git checkout (it has no .git of \
                 its own). `develop = true` allows local changes in a git clone of the package; it does not \
                 allow files without git. If you develop the package without git on purpose, add \
                 `nogit = true` to [packages.{name}] of {c}; otherwise delete {d} and run {install}"
            )
        } else {
            format!(
                "package `{name}` is not a git checkout: {d} has no .git of its own. larktools runs a package \
                 only as installed by larktools -i: a git clone at the commit recorded in {c}. Delete {d} and \
                 run {install} to install it. If you develop the package there without git, set both \
                 `develop = true` and `nogit = true` in [packages.{name}] of {c}"
            )
        });
    }
    if entry.develop {
        return Ok(());
    }
    match tampering(dir, entry).map_err(|e| e.message)? {
        None => Ok(()),
        Some(why) => Err(format!(
            "package `{name}` {why}. larktools runs a package only exactly as installed. Delete {d} and run \
             {install} to restore it; or, if you develop the package, set `develop = true` in \
             [packages.{name}] of {c}"
        )),
    }
}

/// Why the clone `dir` is not exactly what `entry` installed, if it is not: local changes (modified,
/// untracked or ignored files) or another commit than the recorded hash (D70).
fn tampering(dir: &Path, entry: &Entry) -> Result<Option<String>, PkgError> {
    let status = git(Some(dir), &["status", "--porcelain", "--ignored", "--untracked-files=all"])?;
    if !status.is_empty() {
        let files: Vec<&str> = status.lines().map(|l| l.trim_start().split_once(' ').map_or(l, |(_, f)| f.trim_start())).collect();
        let more = if files.len() > 3 { format!(" and {} more", files.len() - 3) } else { String::new() };
        return Ok(Some(format!("has local changes ({}{more})", files[..files.len().min(3)].join(", "))));
    }
    let at = head(dir)?;
    if !entry.hash.is_empty() && at != entry.hash {
        return Ok(Some(format!("is at {}, but config.toml records {}", short(&at), short(&entry.hash))));
    }
    Ok(None)
}

/// Checks a package before any of its code runs (D70, D71): it must be listed in its scope's
/// `config.toml`, and the checkout must be a git clone at exactly the recorded commit, unless
/// `develop = true` (local changes allowed) and `nogit = true` (no clone needed).
///
/// When the files' fingerprint equals the recorded `blake3`, git is not run. Otherwise git checks the
/// clone and, if it passes, the new fingerprint is recorded (a note goes to stderr). `verify = false`
/// in the entry, the project config or the user config switches all of it off.
///
/// `pkg_dir` is `<scope>/installed/<name>`; `scopes` are the lookup scopes (for `project`, `user`).
pub fn verify(pkg_dir: &Path, scopes: &[Scope]) -> Result<(), String> {
    let name = pkg_dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let scope = pkg_dir.parent().and_then(Path::parent).ok_or_else(|| format!("{}: not a package", pkg_dir.display()))?;
    let doc = load_config(scope).map_err(|e| e.message)?;
    let entries = entries(&doc).map_err(|e| format!("{}: {e}", config_file(scope).display()))?;
    let Some(entry) = entries.into_iter().find(|e| e.name == name) else {
        return Err(format!(
            "package `{name}` ({}) is not listed in {}; install packages with larktools -i",
            pkg_dir.display(),
            config_file(scope).display()
        ));
    };
    let project = scopes.iter().any(|s| s.label == "project" && s.dir == scope);
    check_flags(&entry, project, scope)?;
    if !entry.verify {
        return Ok(());
    }
    for s in scopes.iter().filter(|s| s.label == "project" || s.label == "user") {
        if switched_off(&s.dir)? {
            return Ok(());
        }
    }
    if entry.develop {
        // Changes are allowed; only "a clone of its own" is required, unless `nogit`. A `.git` in the
        // directory is enough to tell, without running git. (Without one, `check` explains.)
        if entry.nogit || pkg_dir.join(".git").exists() {
            return Ok(());
        }
        return check(scope, project, pkg_dir, &entry);
    }
    let print = fingerprint(pkg_dir).ok();
    if print.is_some() && print.as_deref() == Some(entry.blake3.as_str()) {
        return Ok(());
    }
    if !git_available() {
        let config = config_file(scope);
        let why = if entry.blake3.is_empty() {
            "has no recorded fingerprint (`blake3`), and checking it".to_owned()
        } else {
            "changed since its fingerprint (`blake3`) was recorded, and checking it".to_owned()
        };
        return Err(format!(
            "package `{name}` {why} needs the git command, which is not on PATH. Install git, or switch \
             the check off with `verify = false`: in [packages.{name}] of {} for this package, at the top \
             of the project's .larktools/config.toml for this project, or at the top of \
             ~/.larktools/config.toml for all projects",
            config.display()
        ));
    }
    check(scope, project, pkg_dir, &entry)?;
    if let Some(print) = print {
        // A clean clone at the recorded commit: record its fingerprint, so the next run needs no git.
        let mut doc = load_config(scope).map_err(|e| e.message)?;
        let mut e = entry.clone();
        e.blake3 = print;
        put_entry(&mut doc, &e);
        save_config(scope, &doc).map_err(|e| e.message)?;
        let verb = if entry.blake3.is_empty() { "recorded" } else { "updated" };
        eprintln!("larktools: package `{name}`: checked with git; {verb} its fingerprint in {}", config_file(scope).display());
    }
    Ok(())
}

/// Whether the `git` command can be started.
fn git_available() -> bool {
    Command::new("git").arg("--version").stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status().is_ok()
}

/// The `origin` URL of a checkout, if it has one.
fn origin(dir: &Path) -> Option<String> {
    git(Some(dir), &["remote", "get-url", "origin"]).ok().filter(|u| !u.is_empty())
}

/// A package checkout must look like a scope.
fn check_layout(dir: &Path, name: &str) -> Result<(), PkgError> {
    if dir.join("commands").is_dir() || dir.join("lib").is_dir() {
        Ok(())
    } else {
        Err(usage(format!("{name}: not a larktools package (no commands/ or lib/ directory)")))
    }
}

// ---------------------------------------------------------------------------------------------------
// Operations
// ---------------------------------------------------------------------------------------------------

/// Runs a package operation on the scope directory `scope` (`<root>/.larktools` or `~/.larktools`).
/// `project` is true for the project scope, whose `installed/` is gitignored (D68).
pub fn run(op: &Op, scope: &Path, project: bool, out: &mut dyn Write) -> Result<(), PkgError> {
    match op {
        Op::Install { url, name, track } => install(scope, project, url, name.as_deref(), track.clone(), out),
        Op::InstallListed => update(scope, project, &[], None, true, out),
        Op::Update { names, track } => update(scope, project, names, track.clone(), false, out),
        Op::Uninstall { name } => uninstall(scope, name, out),
    }
}

fn ensure_scope(scope: &Path, project: bool) -> Result<(), PkgError> {
    std::fs::create_dir_all(scope).map_err(|e| file_error(format!("{}: {e}", scope.display())))?;
    if project {
        let gi = scope.join(".gitignore");
        let text = std::fs::read_to_string(&gi).unwrap_or_default();
        if !text.lines().any(|l| matches!(l.trim(), "installed/" | "/installed/" | "/installed" | "installed")) {
            let mut new = text;
            if !new.is_empty() && !new.ends_with('\n') {
                new.push('\n');
            }
            new.push_str("/installed/\n");
            std::fs::write(&gi, new).map_err(|e| file_error(format!("{}: {e}", gi.display())))?;
        }
    }
    Ok(())
}

fn install(scope: &Path, project: bool, url: &str, name: Option<&str>, track: Option<Track>, out: &mut dyn Write) -> Result<(), PkgError> {
    let name = match name {
        Some(n) => n.to_owned(),
        None => name_from_url(url).ok_or_else(|| usage(format!("{url}: cannot take a package name from it; use --name=N")))?,
    };
    if !valid_package(&name) {
        return Err(usage(format!("{name:?} is not a package name ({NAME_RULE}; not ending with `_`); use --name=N")));
    }
    let mut doc = load_config(scope)?;
    let dir = scope.join("installed").join(&name);
    let listed = entries(&doc).map_err(usage)?.into_iter().find(|e| e.name == name);
    let existing = listed.as_ref().map(|e| e.url.clone()).or_else(|| if dir.exists() { origin(&dir) } else { None });
    match existing {
        // The same repository again: a reinstallation attempt.
        Some(u) if u == url => {
            return Err(usage(format!("package `{name}` from {url} is already installed in {}; use -u to update it", scope.display())));
        }
        // Another repository has the name.
        Some(u) => {
            return Err(usage(format!(
                "the name `{name}` is taken in {} by the package from {u}; give this one another name with --name=N",
                scope.display()
            )));
        }
        None if listed.is_some() || dir.exists() => {
            return Err(usage(format!("{} already exists; give this package another name with --name=N", dir.display())));
        }
        None => {}
    }
    ensure_scope(scope, project)?;
    clone(url, &dir)?;
    let result = (|| {
        let track = match track {
            Some(t) => t,
            None => Track::Branch(git(Some(&dir), &["rev-parse", "--abbrev-ref", "HEAD"])?),
        };
        let hash = checkout(&dir, &track)?;
        check_layout(&dir, &name)?;
        let track = match track {
            Track::Hash(_) => Track::Hash(hash.clone()),
            t => t,
        };
        let blake3 = fingerprint(&dir).map_err(|e| file_error(format!("{}: {e}", dir.display())))?;
        Ok(Entry { name: name.clone(), url: url.to_owned(), track, hash, develop: false, nogit: false, verify: true, blake3 })
    })();
    let entry = match result {
        Ok(e) => e,
        Err(e) => {
            let _ = std::fs::remove_dir_all(&dir);
            return Err(e);
        }
    };
    put_entry(&mut doc, &entry);
    save_config(scope, &doc)?;
    let _ = writeln!(out, "{name}: installed at {} ({})", short(&entry.hash), entry.track);
    Ok(())
}

/// `-u`, and with `only_missing` `-i` without a URL: that installs the missing checkouts and leaves
/// the installed ones as they are.
fn update(scope: &Path, project: bool, names: &[String], track: Option<Track>, only_missing: bool, out: &mut dyn Write) -> Result<(), PkgError> {
    let mut doc = load_config(scope)?;
    let all = entries(&doc).map_err(|e| usage(format!("{}: {e}", config_file(scope).display())))?;
    if track.is_some() && names.len() != 1 {
        return Err(usage("--branch, --tag and --hash with -u need exactly one package name"));
    }
    let chosen: Vec<Entry> = if names.is_empty() {
        all.clone()
    } else {
        let mut v = Vec::new();
        for n in names {
            match all.iter().find(|e| &e.name == n) {
                Some(e) => v.push(e.clone()),
                None => return Err(usage(format!("package `{n}` is not in {}", config_file(scope).display()))),
            }
        }
        v
    };
    if chosen.is_empty() {
        let _ = writeln!(out, "no packages in {}", config_file(scope).display());
        return Ok(());
    }
    ensure_scope(scope, project)?;
    for mut entry in chosen {
        let dir = scope.join("installed").join(&entry.name);
        let before = entry.hash.clone();
        let new_track = track.clone();
        if !dir.exists() {
            // Missing after a clone of the project: install exactly what the config records (D68).
            clone(&entry.url, &dir)?;
            let target = match &new_track {
                Some(t) => t.clone(),
                None if !entry.hash.is_empty() => Track::Hash(entry.hash.clone()),
                None => entry.track.clone(),
            };
            let installed = checkout(&dir, &target).inspect_err(|_| {
                let _ = std::fs::remove_dir_all(&dir);
            })?;
            if let Track::Branch(b) = &entry.track
                && new_track.is_none()
            {
                // Stay on the branch, at the recorded commit.
                git(Some(&dir), &["checkout", "--quiet", "-B", b, &installed])?;
            }
            if let Some(t) = new_track {
                entry.track = t;
            }
            entry.hash = installed;
            if let Track::Hash(_) = entry.track {
                entry.track = Track::Hash(entry.hash.clone());
            }
            entry.blake3 = fingerprint(&dir).map_err(|e| file_error(format!("{}: {e}", dir.display())))?;
            put_entry(&mut doc, &entry);
            let _ = writeln!(out, "{}: installed at {} ({})", entry.name, short(&entry.hash), entry.track);
            continue;
        }
        if only_missing {
            let _ = writeln!(out, "{}: already installed at {}; left alone", entry.name, short(&entry.hash));
            continue;
        }
        check_flags(&entry, project, scope).map_err(usage)?;
        check(scope, project, &dir, &entry).map_err(usage)?;
        if entry.develop {
            let _ = writeln!(out, "{}: developer checkout (develop = true); left alone", entry.name);
            continue;
        }
        let print = |dir: &Path| fingerprint(dir).map_err(|e| file_error(format!("{}: {e}", dir.display())));
        if let Some(t) = new_track {
            entry.track = t;
        } else if !matches!(entry.track, Track::Branch(_)) {
            let _ = writeln!(out, "{}: pinned to {}; left alone", entry.name, entry.track);
            entry.blake3 = print(&dir)?;
            put_entry(&mut doc, &entry);
            continue;
        }
        entry.hash = checkout(&dir, &entry.track)?;
        if let Track::Hash(_) = entry.track {
            entry.track = Track::Hash(entry.hash.clone());
        }
        entry.blake3 = print(&dir)?;
        put_entry(&mut doc, &entry);
        if before == entry.hash {
            let _ = writeln!(out, "{}: up to date at {} ({})", entry.name, short(&entry.hash), entry.track);
        } else {
            let _ = writeln!(out, "{}: {} -> {} ({})", entry.name, short(&before), short(&entry.hash), entry.track);
        }
    }
    save_config(scope, &doc)
}

fn uninstall(scope: &Path, name: &str, out: &mut dyn Write) -> Result<(), PkgError> {
    let mut doc = load_config(scope)?;
    let dir = scope.join("installed").join(name);
    let in_config = doc.get("packages").and_then(|p| p.as_table_like()).is_some_and(|t| t.contains_key(name));
    if !dir.exists() && !in_config {
        return Err(usage(format!("package `{name}` is not installed in {}", scope.display())));
    }
    if dir.exists() {
        std::fs::remove_dir_all(&dir).map_err(|e| file_error(format!("{}: {e}", dir.display())))?;
    }
    if in_config {
        if let Some(t) = doc.get_mut("packages").and_then(|p| p.as_table_like_mut()) {
            t.remove(name);
        }
        save_config(scope, &doc)?;
    }
    let _ = writeln!(out, "{name}: uninstalled");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fingerprints() {
        let dir = std::env::temp_dir().join(format!("larktools-fp-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("lib")).unwrap();
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        std::fs::write(dir.join("lib/a.star"), "x = 1\n").unwrap();
        let first = fingerprint(&dir).unwrap();
        std::fs::write(dir.join("lib/a.star"), "x = 1\r\n").unwrap();
        std::fs::write(dir.join(".git/HEAD"), "anything").unwrap();
        assert_eq!(fingerprint(&dir).unwrap(), first, "CRLF and .git do not count");
        std::fs::write(dir.join("junk"), "").unwrap();
        assert_ne!(fingerprint(&dir).unwrap(), first, "a new file does");
        std::fs::remove_file(dir.join("junk")).unwrap();
        std::fs::rename(dir.join("lib/a.star"), dir.join("lib/b.star")).unwrap();
        assert_ne!(fingerprint(&dir).unwrap(), first, "so does a rename");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn names_from_urls() {
        assert_eq!(name_from_url("git@github.com:verhas/larktools-markdown.git").as_deref(), Some("larktools-markdown"));
        assert_eq!(name_from_url("https://example.org/x/md/").as_deref(), Some("md"));
        assert_eq!(name_from_url("/tmp/repos/md.git").as_deref(), Some("md"));
        assert_eq!(name_from_url(""), None);
    }

    #[test]
    fn config_round_trip_keeps_other_content() {
        let mut doc: DocumentMut = "# my config\npath = [\"~/x\"]\n".parse().unwrap();
        let e = Entry { name: "md".into(), url: "u".into(), track: Track::Tag("v1".into()), hash: "abc".into(), develop: false, nogit: false, verify: true, blake3: String::new() };
        put_entry(&mut doc, &e);
        let text = doc.to_string();
        assert!(text.starts_with("# my config\npath = [\"~/x\"]\n"), "{text}");
        assert!(text.contains("[packages.md]\nurl = \"u\"\ntag = \"v1\"\nhash = \"abc\"\n"), "{text}");
        assert_eq!(entries(&doc).unwrap(), vec![e]);
        let pinned: DocumentMut = "[packages.p]\nurl = \"u\"\nhash = \"c1\"\n".parse().unwrap();
        assert_eq!(entries(&pinned).unwrap()[0].track, Track::Hash("c1".into()));
    }
}
