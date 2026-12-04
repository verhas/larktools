//! Expansion of document arguments that contain glob characters, as a Unix shell does (spec §3.3,
//! D22, D40). On Unix the shell has already expanded them; larktools does it on Windows, whose shells
//! do not, so a command behaves the same everywhere.
//!
//! The syntax is that of POSIX `sh` filename expansion, plus `**`: `*`, `?`, `[…]` (`[!…]` negates),
//! `**` for any number of directories. A `*` or `?` does not match a leading `.` unless the pattern
//! spells it. Gitignored and secret files are skipped (D40). A pattern that matches nothing is an
//! error, as in zsh. The matches are sorted. On Windows `\` separates directories, so a glob
//! character is made literal with brackets: `[*]`.

use std::path::Path;

use crate::exit;
use crate::fs::{ProjectPath, Sandbox};

/// Whether `arg` contains a glob character.
pub fn has_glob(arg: &str) -> bool {
    arg.contains(['*', '?', '['])
}

/// The files `pattern` matches, each spelled as the shell would: the pattern's literal directory
/// prefix as written, then the matched path below it. `backslash` makes `\` a directory separator
/// (Windows) instead of an escape. Errors carry an exit code.
pub fn expand(pattern: &str, cwd: &Path, root: &Path, sandbox: &Sandbox, backslash: bool) -> Result<Vec<String>, (u8, String)> {
    let is_sep = |c: char| c == '/' || (backslash && c == '\\');
    let parts: Vec<&str> = pattern.split(is_sep).collect();
    let Some(first) = parts.iter().position(|p| has_glob(p)) else {
        return Ok(vec![pattern.to_owned()]);
    };
    if parts.last() == Some(&"") {
        return Err((exit::USAGE, format!("{pattern}: a pattern ending in a separator matches directories, not documents")));
    }
    let rest: Vec<&str> = parts[first..].iter().copied().filter(|p| !p.is_empty() && *p != ".").collect();
    if rest.contains(&"..") {
        return Err((exit::USAGE, format!("{pattern}: `..` after a glob character is not supported")));
    }
    // The literal directory before the first glob component, exactly as written (with its separator).
    let prefix_len: usize = parts[..first].iter().map(|p| p.len() + 1).sum();
    let prefix = &pattern[..prefix_len];
    let no_match = || (exit::USAGE, format!("{pattern}: no matches (gitignored and secret files are skipped)"));
    let dir = if backslash { prefix.replace('\\', "/") } else { prefix.to_owned() };
    let base = cwd.join(if dir.is_empty() { "." } else { &dir }).canonicalize().map_err(|_| no_match())?;
    let rel = base
        .strip_prefix(root)
        .map_err(|_| (exit::USAGE, format!("{pattern}: outside the project root {}", root.display())))?;
    let base_components: Vec<String> = rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
    let base_dir = ProjectPath::new(&base_components.join("/")).map_err(|e| (exit::USAGE, format!("{pattern}: {e}")))?;

    let mut full: Vec<String> = base_components.iter().map(|c| globset::escape(c)).collect();
    full.extend(rest.iter().map(|p| (*p).to_owned()));
    let matcher = globset::GlobBuilder::new(&full.join("/"))
        .literal_separator(true)
        .backslash_escape(!backslash)
        .build()
        .map_err(|e| (exit::USAGE, format!("{pattern}: {e}")))?
        .compile_matcher();
    // Which pattern components spell a leading dot, counted below the base directory.
    let dotted: Vec<bool> = rest.iter().map(|p| p.starts_with('.')).collect();
    let sep = if backslash && pattern.contains('\\') { "\\" } else { "/" };

    let files = sandbox.list_files().map_err(|e| (exit::FILE, format!("{pattern}: {e}")))?;
    let mut out = Vec::new();
    for path in files {
        if !matcher.is_match(path.as_str()) {
            continue;
        }
        let Some(below) = path.strip_dir(&base_dir) else { continue };
        let hidden = below.split('/').enumerate().any(|(k, c)| c.starts_with('.') && !dotted.get(k).copied().unwrap_or(false));
        if hidden {
            continue;
        }
        out.push(format!("{prefix}{}", below.split('/').collect::<Vec<_>>().join(sep)));
    }
    if out.is_empty() {
        return Err(no_match());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs::DiskFs;
    use std::sync::Arc;

    fn project(files: &[&str]) -> std::path::PathBuf {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "larktools-glob-{}-{}",
            std::process::id(),
            N.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".larktools")).unwrap();
        for f in files {
            let p = dir.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, "x").unwrap();
        }
        dir.canonicalize().unwrap()
    }

    fn run(root: &Path, cwd: &str, pattern: &str, backslash: bool) -> Result<Vec<String>, (u8, String)> {
        let sandbox = Sandbox::new(Arc::new(DiskFs::new(root).unwrap()));
        expand(pattern, &root.join(cwd), root, &sandbox, backslash)
    }

    #[test]
    fn expands_like_a_shell() {
        let root = project(&[
            "a.md",
            "b.md",
            "c.txt",
            ".hidden.md",
            "docs/x.md",
            "docs/sub/y.md",
            "docs/.d/z.md",
            "skip.md",
            ".env",
            "k.pem",
            "[lit].md",
        ]);
        std::fs::write(root.join(".gitignore"), "skip.md\n").unwrap();
        let ok = |cwd, p, bs| run(&root, cwd, p, bs).unwrap();
        assert_eq!(ok("", "*.md", false), ["[lit].md", "a.md", "b.md"]);
        assert_eq!(ok("", ".*.md", false), [".hidden.md"]);
        assert_eq!(ok("", "?.md", false), ["a.md", "b.md"]);
        assert_eq!(ok("", "[!a].md", false), ["b.md"]);
        assert_eq!(ok("", "docs/*.md", false), ["docs/x.md"]);
        assert_eq!(ok("", "docs/**/*.md", false), ["docs/sub/y.md", "docs/x.md"]);
        assert_eq!(ok("", "*/*.md", false), ["docs/x.md"]);
        assert_eq!(ok("docs", "../*.md", false), ["../[lit].md", "../a.md", "../b.md"]);
        assert_eq!(ok("docs/sub", "*.md", false), ["y.md"]);
        assert_eq!(ok("", "[[]lit].md", false), ["[lit].md"]);
    }

    #[test]
    fn windows_separators_and_errors() {
        let root = project(&["docs/x.md", "docs/sub/y.md", "k.pem", "a.md"]);
        assert_eq!(run(&root, "", "docs\\*.md", true).unwrap(), ["docs\\x.md"]);
        assert_eq!(run(&root, "", "docs\\**\\*.md", true).unwrap(), ["docs\\sub\\y.md", "docs\\x.md"]);
        let abs = format!("{}{}*.md", root.display(), std::path::MAIN_SEPARATOR);
        assert_eq!(run(&root, "docs", &abs, cfg!(windows)).unwrap(), [format!("{}{}a.md", root.display(), std::path::MAIN_SEPARATOR)]);
        let (code, msg) = run(&root, "", "*.pem", false).unwrap_err();
        assert_eq!(code, exit::USAGE);
        assert!(msg.contains("no matches"), "{msg}");
        assert_eq!(run(&root, "", "*/", false).unwrap_err().0, exit::USAGE);
        assert_eq!(run(&root, "", "*/../a.md", false).unwrap_err().0, exit::USAGE);
        assert_eq!(run(&root, "", "../*", false).unwrap_err().0, exit::USAGE);
        assert_eq!(run(&root, "", "nodir/*.md", false).unwrap_err().0, exit::USAGE);
    }
}
