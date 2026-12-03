//! Packages: `-i`, `-u`, `--uninstall` (spec §8, D28, D39, D68, D69).
//!
//! A package is a git repository laid out like a scope (`commands/`, `lib/`), cloned with the `git`
//! command into `<scope>/installed/<name>`. The scope's `config.toml` records what to install:
//!
//! ```toml
//! [packages.markdown]
//! url = "git@github.com:verhas/larktools-markdown.git"
//! branch = "main"      # follows the branch; or tag = "v1.2"; neither: pinned to `commit`
//! commit = "4f2c…"     # the checked-out commit
//! ```
//!
//! larktools fetches only when asked to, by these commands.

use std::fmt;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

use toml_edit::{DocumentMut, Item, Table, value};

use crate::exit;
use crate::lookup::valid_name;

/// What a package follows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Track {
    /// Follows the branch: `-u` moves to its newest commit.
    Branch(String),
    /// Pinned to a tag.
    Tag(String),
    /// Pinned to a commit.
    Commit(String),
}

impl fmt::Display for Track {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Track::Branch(b) => write!(f, "branch {b}"),
            Track::Tag(t) => write!(f, "tag {t}"),
            Track::Commit(c) => write!(f, "commit {}", short(c)),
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
    pub commit: String,
}

/// A package operation.
#[derive(Debug, Clone)]
pub enum Op {
    Install { url: String, name: Option<String>, track: Option<Track> },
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
        let t = item.as_table_like().ok_or_else(|| format!("packages.{name} must be a table"))?;
        let get = |k: &str| t.get(k).and_then(|v| v.as_str()).map(str::to_owned);
        let url = get("url").ok_or_else(|| format!("packages.{name}: no url"))?;
        let commit = get("commit").unwrap_or_default();
        let track = match (get("branch"), get("tag")) {
            (Some(b), None) => Track::Branch(b),
            (None, Some(tg)) => Track::Tag(tg),
            (None, None) if !commit.is_empty() => Track::Commit(commit.clone()),
            (None, None) => return Err(format!("packages.{name}: needs branch, tag or commit")),
            (Some(_), Some(_)) => return Err(format!("packages.{name}: branch and tag both given")),
        };
        out.push(Entry { name: name.to_owned(), url, track, commit });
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
    let mut t = Table::new();
    t.insert("url", value(e.url.as_str()));
    match &e.track {
        Track::Branch(b) => {
            t.insert("branch", value(b.as_str()));
        }
        Track::Tag(tg) => {
            t.insert("tag", value(tg.as_str()));
        }
        Track::Commit(_) => {}
    }
    t.insert("commit", value(e.commit.as_str()));
    packages.insert(&e.name, Item::Table(t));
}

/// Whether a scope's config lists `package` (for "run larktools -u", D68).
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
        Track::Commit(c) => {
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

fn require_clean(dir: &Path, name: &str) -> Result<(), PkgError> {
    if !git(Some(dir), &["status", "--porcelain"])?.is_empty() {
        return Err(usage(format!("{name}: {} has local changes; commit or discard them first", dir.display())));
    }
    Ok(())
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
        Op::Update { names, track } => update(scope, project, names, track.clone(), out),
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
    if !valid_name(&name) {
        return Err(usage(format!("{name:?} is not a package name ([a-z0-9][a-z0-9_-]*); use --name=N")));
    }
    let mut doc = load_config(scope)?;
    let dir = scope.join("installed").join(&name);
    if dir.exists() || entries(&doc).map_err(usage)?.iter().any(|e| e.name == name) {
        return Err(usage(format!("package `{name}` is already installed in {}; use -u to update it", scope.display())));
    }
    ensure_scope(scope, project)?;
    clone(url, &dir)?;
    let result = (|| {
        let track = match track {
            Some(t) => t,
            None => Track::Branch(git(Some(&dir), &["rev-parse", "--abbrev-ref", "HEAD"])?),
        };
        let commit = checkout(&dir, &track)?;
        check_layout(&dir, &name)?;
        let track = match track {
            Track::Commit(_) => Track::Commit(commit.clone()),
            t => t,
        };
        Ok(Entry { name: name.clone(), url: url.to_owned(), track, commit })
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
    let _ = writeln!(out, "{name}: installed at {} ({})", short(&entry.commit), entry.track);
    Ok(())
}

fn update(scope: &Path, project: bool, names: &[String], track: Option<Track>, out: &mut dyn Write) -> Result<(), PkgError> {
    let mut doc = load_config(scope)?;
    let all = entries(&doc).map_err(|e| usage(format!("{}: {e}", config_file(scope).display())))?;
    if track.is_some() && names.len() != 1 {
        return Err(usage("--branch, --tag and --commit with -u need exactly one package name"));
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
        let before = entry.commit.clone();
        let new_track = track.clone();
        if !dir.exists() {
            // Missing after a clone of the project: install exactly what the config records (D68).
            clone(&entry.url, &dir)?;
            let target = match &new_track {
                Some(t) => t.clone(),
                None if !entry.commit.is_empty() => Track::Commit(entry.commit.clone()),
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
            entry.commit = installed;
            if let Track::Commit(_) = entry.track {
                entry.track = Track::Commit(entry.commit.clone());
            }
            put_entry(&mut doc, &entry);
            let _ = writeln!(out, "{}: installed at {} ({})", entry.name, short(&entry.commit), entry.track);
            continue;
        }
        require_clean(&dir, &entry.name)?;
        if let Some(t) = new_track {
            entry.track = t;
        } else if !matches!(entry.track, Track::Branch(_)) {
            let _ = writeln!(out, "{}: pinned to {}; left alone", entry.name, entry.track);
            continue;
        }
        entry.commit = checkout(&dir, &entry.track)?;
        if let Track::Commit(_) = entry.track {
            entry.track = Track::Commit(entry.commit.clone());
        }
        put_entry(&mut doc, &entry);
        if before == entry.commit {
            let _ = writeln!(out, "{}: up to date at {} ({})", entry.name, short(&entry.commit), entry.track);
        } else {
            let _ = writeln!(out, "{}: {} -> {} ({})", entry.name, short(&before), short(&entry.commit), entry.track);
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
    fn names_from_urls() {
        assert_eq!(name_from_url("git@github.com:verhas/larktools-markdown.git").as_deref(), Some("larktools-markdown"));
        assert_eq!(name_from_url("https://example.org/x/md/").as_deref(), Some("md"));
        assert_eq!(name_from_url("/tmp/repos/md.git").as_deref(), Some("md"));
        assert_eq!(name_from_url(""), None);
    }

    #[test]
    fn config_round_trip_keeps_other_content() {
        let mut doc: DocumentMut = "# my config\npath = [\"~/x\"]\n".parse().unwrap();
        let e = Entry { name: "md".into(), url: "u".into(), track: Track::Tag("v1".into()), commit: "abc".into() };
        put_entry(&mut doc, &e);
        let text = doc.to_string();
        assert!(text.starts_with("# my config\npath = [\"~/x\"]\n"), "{text}");
        assert!(text.contains("[packages.md]\nurl = \"u\"\ntag = \"v1\"\ncommit = \"abc\"\n"), "{text}");
        assert_eq!(entries(&doc).unwrap(), vec![e]);
        let pinned: DocumentMut = "[packages.p]\nurl = \"u\"\ncommit = \"c1\"\n".parse().unwrap();
        assert_eq!(entries(&pinned).unwrap()[0].track, Track::Commit("c1".into()));
    }
}
