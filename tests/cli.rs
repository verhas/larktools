//! End-to-end tests: the `larktools` binary on throwaway projects.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

struct Project {
    dir: PathBuf,
    home: PathBuf,
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.dir.parent().unwrap());
    }
}

struct Out {
    code: i32,
    stdout: String,
    stderr: String,
}

impl Project {
    fn new(files: &[(&str, &str)]) -> Project {
        static N: AtomicUsize = AtomicUsize::new(0);
        let base = std::env::temp_dir().join(format!("larktools-cli-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
        let _ = std::fs::remove_dir_all(&base);
        let dir = base.join("proj");
        let home = base.join("home");
        std::fs::create_dir_all(dir.join(".larktools")).unwrap();
        std::fs::create_dir_all(&home).unwrap();
        let p = Project { dir: dir.canonicalize().unwrap(), home };
        for (path, content) in files {
            p.write(path, content);
        }
        p
    }

    fn write(&self, path: &str, content: &str) {
        let f = self.dir.join(path);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, content).unwrap();
    }

    fn read(&self, path: &str) -> String {
        std::fs::read_to_string(self.dir.join(path)).unwrap()
    }

    fn run_in(&self, cwd: &Path, args: &[&str], stdin: &str) -> Out {
        let mut child = Command::new(env!("CARGO_BIN_EXE_larktools"))
            .args(args)
            .current_dir(cwd)
            .env("HOME", &self.home)
            .env("TZ", "UTC")
            .env_remove("LARKTOOLS_PATH")
            .env_remove("SOURCE_DATE_EPOCH")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        use std::io::Write;
        child.stdin.take().unwrap().write_all(stdin.as_bytes()).unwrap();
        let o = child.wait_with_output().unwrap();
        Out {
            code: o.status.code().unwrap_or(-1),
            stdout: String::from_utf8_lossy(&o.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&o.stderr).into_owned(),
        }
    }

    fn run(&self, args: &[&str]) -> Out {
        self.run_in(&self.dir, args, "")
    }

    /// Runs with a PATH on which there is no git.
    fn run_without_git(&self, args: &[&str]) -> Out {
        let empty = self.home.join("empty-bin");
        std::fs::create_dir_all(&empty).unwrap();
        let o = Command::new(env!("CARGO_BIN_EXE_larktools"))
            .args(args)
            .current_dir(&self.dir)
            .env("HOME", &self.home)
            .env("PATH", &empty)
            .env("TZ", "UTC")
            .env_remove("LARKTOOLS_PATH")
            .env_remove("SOURCE_DATE_EPOCH")
            .stdin(Stdio::null())
            .output()
            .unwrap();
        Out {
            code: o.status.code().unwrap_or(-1),
            stdout: String::from_utf8_lossy(&o.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&o.stderr).into_owned(),
        }
    }

    /// Adds a command.
    fn command(&self, name: &str, source: &str) {
        self.write(&format!(".larktools/commands/{name}.star"), source);
    }
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let target = to.join(e.file_name());
        if e.path().is_dir() {
            copy_dir(&e.path(), &target);
        } else {
            std::fs::copy(e.path(), target).unwrap();
        }
    }
}

const EXAMPLE_DOCS: [&str; 2] = ["docs/01-intro.md", "docs/02-usage.md"];

#[test]
fn examples_match_the_expected_output() {
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples");
    for command in ["number", "align-tables"] {
        let p = Project::new(&[]);
        copy_dir(&examples.join(".larktools"), &p.dir.join(".larktools"));
        copy_dir(&examples.join("docs"), &p.dir.join("docs"));
        let mut args = vec!["--no-bak", command];
        args.extend(EXAMPLE_DOCS);
        let out = p.run(&args);
        assert_eq!(out.code, 0, "{command}: {}", out.stderr);
        for doc in EXAMPLE_DOCS {
            let expected = std::fs::read_to_string(examples.join("expected").join(command).join(Path::new(doc).file_name().unwrap())).unwrap();
            assert_eq!(p.read(doc), expected, "{command} {doc}");
        }
        // Idempotent: --check passes and a rerun changes nothing.
        let mut check = vec!["--check", command];
        check.extend(EXAMPLE_DOCS);
        assert_eq!(p.run(&check).code, 0, "{command} --check after apply");
    }
}

#[test]
fn diff_and_check_write_nothing() {
    let p = Project::new(&[("a.md", "hello\n")]);
    p.command("shout", "def main(ctx, docs):\n    for d in docs:\n        d.propose(d.text.upper())\n");
    let out = p.run(&["--diff", "shout", "a.md"]);
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(out.stdout.contains("--- a/a.md\n+++ b/a.md\n"), "{}", out.stdout);
    assert!(out.stdout.contains("-hello\n+HELLO\n"), "{}", out.stdout);
    let out = p.run(&["--check", "shout", "a.md"]);
    assert_eq!(out.code, 1);
    assert!(out.stderr.contains("a.md: would change"));
    assert_eq!(p.read("a.md"), "hello\n");
    assert_eq!(p.run(&["shout", "a.md"]).code, 0);
    assert_eq!(p.read("a.md"), "HELLO\n");
    // Not in git: a .bak copy is kept.
    assert_eq!(p.read("a.md.bak"), "hello\n");
}

#[test]
fn line_endings_and_bom_are_restored() {
    let p = Project::new(&[]);
    std::fs::write(p.dir.join("w.txt"), b"\xEF\xBB\xBFa\r\nb\r\n").unwrap();
    p.command("x", "def main(ctx, docs):\n    d = docs[0]\n    d.propose(d.text.replace('a', 'A'))\n");
    assert_eq!(p.run(&["--no-bak", "x", "w.txt"]).code, 0);
    assert_eq!(std::fs::read(p.dir.join("w.txt")).unwrap(), b"\xEF\xBB\xBFA\r\nb\r\n");
}

#[test]
fn failures_write_nothing_unless_partial() {
    let p = Project::new(&[("a.md", "a\n"), ("b.md", "b\n")]);
    p.command(
        "fix",
        "def main(ctx, docs):\n    for d in docs:\n        if d.name == 'b.md':\n            d.error('bad line', 1)\n        d.propose(d.text + 'fixed\\n')\n",
    );
    let out = p.run(&["--no-bak", "fix", "a.md", "b.md"]);
    assert_eq!(out.code, 2);
    assert!(out.stderr.contains("b.md:1: error: bad line"), "{}", out.stderr);
    assert!(out.stderr.contains("nothing written"), "{}", out.stderr);
    assert_eq!(p.read("a.md"), "a\n");
    let out = p.run(&["--no-bak", "--partial", "fix", "a.md", "b.md"]);
    assert_eq!(out.code, 2);
    assert_eq!(p.read("a.md"), "a\nfixed\n");
    assert_eq!(p.read("b.md"), "b\n");
}

#[test]
fn script_problems_stop_the_run() {
    let p = Project::new(&[("a.md", "a\n")]);
    p.command("lazy", "def main(ctx, docs):\n    pass\n");
    let out = p.run(&["lazy", "a.md"]);
    assert_eq!(out.code, 2);
    assert!(out.stderr.contains("not finished: a.md"), "{}", out.stderr);

    p.command("twice", "def main(ctx, docs):\n    docs[0].checked()\n    docs[0].checked()\n");
    let out = p.run(&["twice", "a.md"]);
    assert_eq!(out.code, 2);
    assert!(out.stderr.contains("already finished (checked)"), "{}", out.stderr);

    p.command("opt", "def main(ctx, docs):\n    w = ctx.option('width', 80)\n    n = ctx.option('name')\n    for d in docs:\n        d.propose('%s %d\\n' % (n, w))\n");
    let out = p.run(&["opt", "a.md"]);
    assert_eq!(out.code, 2);
    assert!(out.stderr.contains("`--name` is required"), "{}", out.stderr);
    let out = p.run(&["opt", "--name=x", "--widht=3", "a.md"]);
    assert_eq!(out.code, 2);
    assert!(out.stderr.contains("`--widht` was not used by `opt` (misspelled, or not valid with the other options given)"), "{}", out.stderr);
    let out = p.run(&["opt", "--name=x", "--width=abc", "a.md"]);
    assert!(out.stderr.contains("`--width`: not a number"), "{}", out.stderr);
    let out = p.run(&["--no-bak", "opt", "--name=x", "--width=3", "a.md"]);
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(p.read("a.md"), "x 3\n");
    assert_eq!(p.run(&["opt", "--name=x", "--name=y", "a.md"]).code, 3);

    let out = p.run(&["nosuch", "a.md"]);
    assert_eq!(out.code, 3);
    assert!(out.stderr.contains("unknown command `nosuch`"), "{}", out.stderr);
    assert_eq!(p.run(&["lazy", "missing.md"]).code, 4);
    std::fs::create_dir_all(p.dir.join("sub")).unwrap();
    assert_eq!(p.run(&["lazy", "sub"]).code, 3);
    assert_eq!(p.run(&["lazy", "a.md", "./a.md"]).code, 3);
}

#[test]
fn levels_and_secrets() {
    let p = Project::new(&[
        ("a.md", "a\n"),
        ("data/v.txt", "42\n"),
        (".env", "SECRET=1\n"),
        (".gitignore", "build/\n"),
        ("build/out.txt", "x\n"),
        ("data/w.txt", "w\n"),
    ]);
    p.command(
        "read",
        "def main(ctx, docs):\n    ctx.require(level=2)\n    d = docs[0]\n    v = d.file('data/v.txt').text.strip()\n    e = [d.exists(x) for x in ['.env', 'build/out.txt', '//data/v.txt', 'nope']]\n    d.propose(v + ' ' + str(e) + '\\n')\n",
    );
    let out = p.run(&["read", "a.md"]);
    assert_eq!(out.code, 2);
    assert!(out.stderr.contains("needs -a2"), "{}", out.stderr);
    let out = p.run(&["-a2", "--no-bak", "read", "a.md"]);
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(p.read("a.md"), "42 [False, False, True, False]\n");

    p.command(
        "list",
        "def main(ctx, docs):\n    names = [f.path for f in ctx.glob('//**/*')]\n    docs[0].propose('\\n'.join(names) + '\\n')\n",
    );
    assert_eq!(p.run(&["-a2", "list", "a.md"]).code, 2);
    let out = p.run(&["-a3", "--no-bak", "list", "a.md"]);
    assert_eq!(out.code, 0, "{}", out.stderr);
    let listed = p.read("a.md");
    assert!(listed.contains("//data/v.txt"), "{listed}");
    assert!(!listed.contains(".env") && !listed.contains("build/"), "{listed}");

    p.command("escape", "def main(ctx, docs):\n    docs[0].file('../../x')\n");
    let out = p.run(&["-a2", "escape", "a.md"]);
    assert!(out.stderr.contains("leaves the project root"), "{}", out.stderr);
    // A secret is not a document either.
    assert_eq!(p.run(&["list", ".env"]).code, 4);
}

#[test]
fn filter_mode_reads_stdin() {
    let p = Project::new(&[]);
    p.command("up", "def main(ctx, docs):\n    docs[0].propose(docs[0].text.upper())\n");
    let out = p.run_in(&p.dir, &["up", "-"], "abc\n");
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(out.stdout, "ABC\n");
}

#[test]
fn output_goes_to_stdout() {
    let p = Project::new(&[("a.md", "# A\n"), ("b.md", "# B\n")]);
    let titles = "def main(ctx, docs):\n    for d in docs:\n        ctx.output(d.path + ': ' + d.lines[0])\n        d.checked()\n";
    p.command("titles", titles);
    let out = p.run(&["titles", "a.md", "b.md"]);
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(out.stdout, "a.md: # A\nb.md: # B\n");
    // With `-`, the output replaces the unchanged document on stdout.
    let out = p.run_in(&p.dir, &["titles", "-"], "# S\n");
    assert_eq!((out.code, out.stdout.as_str()), (0, "-: # S\n"), "{}", out.stderr);
    // --check judges documents only.
    let out = p.run(&["--check", "titles", "a.md"]);
    assert_eq!((out.code, out.stdout.as_str()), (0, ""), "{}", out.stderr);
    // A failed document does not hide the output; a stopped script has none.
    p.command("half", "def main(ctx, docs):\n    ctx.output('found')\n    docs[0].failed('no')\n");
    let out = p.run(&["half", "a.md"]);
    assert_eq!((out.code, out.stdout.as_str()), (2, "found\n"), "{}", out.stderr);
    p.command("stops", "def main(ctx, docs):\n    ctx.output('found')\n    fail('no')\n");
    let out = p.run(&["stops", "a.md"]);
    assert_eq!((out.code, out.stdout.as_str()), (2, ""), "{}", out.stderr);
    // Changing the document and writing output cannot share stdout.
    p.command("both", "def main(ctx, docs):\n    ctx.output('x')\n    docs[0].propose('y')\n");
    let out = p.run_in(&p.dir, &["both", "-"], "z");
    assert_eq!((out.code, out.stdout.as_str()), (2, ""));
    assert!(out.stderr.contains("only one can go to stdout"), "{}", out.stderr);
}

const PRICES: &str = r#"
load("markdown.star", "time_generated", "set_front_matter")

def main(ctx, docs):
    ctx.require(level=2)
    for doc in docs:
        price = doc.file("//data/price.txt").text.strip()
        lines = doc.lines
        new = "\n".join([("Price: " + price if l.startswith("Price:") else l) for l in lines])
        if new == doc.text:
            doc.checked()
        else:
            doc.propose(set_front_matter(new, "generated", ctx.now.iso(tz="utc")))
"#;

#[test]
fn stored_times_and_check_replay() {
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples");
    let p = Project::new(&[("data/price.txt", "10\n"), ("a.md", "# A\nPrice: 0\n"), ("b.md", "# B\nPrice: 0\n")]);
    copy_dir(&examples.join(".larktools/lib"), &p.dir.join(".larktools/lib"));
    p.command("prices", PRICES);

    let out = p.run(&["-a2", "--no-bak", "--now", "2026-01-01T10:00:00Z", "prices", "a.md", "b.md"]);
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(p.read("a.md"), "---\ngenerated: \"2026-01-01T10:00:00Z\"\n---\n# A\nPrice: 10\n");

    // Nothing changed: --check replays at the stored time and passes, whatever the clock says.
    let out = p.run(&["-a2", "--check", "prices", "a.md", "b.md"]);
    assert_eq!(out.code, 0, "{}", out.stderr);

    // A rerun later changes nothing: the script keeps the stored time when the content is the same.
    assert_eq!(p.run(&["-a2", "--no-bak", "--now", "2026-02-01T00:00:00Z", "prices", "a.md", "b.md"]).code, 0);
    assert!(p.read("a.md").contains("2026-01-01T10:00:00Z"));

    // The price moves: --check fails, apply restamps.
    p.write("data/price.txt", "12\n");
    assert_eq!(p.run(&["-a2", "--check", "prices", "a.md", "b.md"]).code, 1);
    assert_eq!(p.run(&["-a2", "--no-bak", "--now", "2026-03-01T00:00:00Z", "prices", "a.md"]).code, 0);
    assert_eq!(p.read("a.md"), "---\ngenerated: \"2026-03-01T00:00:00Z\"\n---\n# A\nPrice: 12\n");

    // a.md and b.md now have different stored times; b.md is still out of date (old price).
    let out = p.run(&["-a2", "--check", "prices", "a.md", "b.md"]);
    assert_eq!(out.code, 1);
    assert!(out.stderr.contains("b.md: would change") && !out.stderr.contains("a.md: would change"), "{}", out.stderr);
    assert_eq!(p.run(&["-a2", "--no-bak", "--now", "2026-03-02T00:00:00Z", "prices", "b.md"]).code, 0);
    // Two stored times, both up to date: two runs, both judged fine.
    let out = p.run(&["-a2", "--check", "prices", "a.md", "b.md"]);
    assert_eq!(out.code, 0, "{}", out.stderr);
}

#[test]
fn time_values() {
    let p = Project::new(&[("a.md", "x\n")]);
    p.command(
        "t",
        r#"
def main(ctx, docs):
    t = ctx.now
    p = time.parse("2026-12-02T13:42:05.5+01:00")
    out = [
        str(t.epoch), str(t.filetime), t.iso(), t.utc.zone, str(t.local.weekday),
        p.iso(tz="utc", digits=1), str(p.epoch), p.format("%Y-%m-%d %H:%M", "utc"), str(p < t),
    ]
    docs[0].propose("\n".join(out) + "\n")
"#,
    );
    let out = p.run(&["--no-bak", "--now", "2026-12-02T12:00:00Z", "t", "a.md"]);
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(
        p.read("a.md"),
        "1796212800\n134406864000000000\n2026-12-02T12:00:00+00:00\nUTC\n2\n2026-12-02T12:42:05.5Z\n1796215325\n2026-12-02 12:42\nFalse\n"
    );
}

#[test]
fn host_modules() {
    let p = Project::new(&[("a.md", "x\n")]);
    p.command(
        "m",
        r#"
def main(ctx, docs):
    m = re.search(r"(?P<k>\w+)=(\d+)", "ä a=12 b=3")
    out = [
        m.group(), m.group("k"), str(m.groups()), str(m.start()), str(m.span(2)),
        str(re.findall(r"(\w)=(\d+)", "a=1 b=22")),
        re.sub(r"(\w)=(\d)", r"\2=\1", "a=1 b=2"),
        re.sub(r"\d", lambda m: str(int(m.group()) * 2), "a1b4"),
        str(re.split(r"(,)", "a,b")), str(re.match("b", "ab")), str(re.match("b", "ab", 1) != None),
        str(re.fullmatch(r"\d+", "123") != None),
        str(text.width("日本a")), "[" + text.pad("ab", 6, "center") + "]", str(text.leading("  #x", " #")),
        str(text.split_unescaped("a|b\\|c", "|")), text.normalize("e\u0301") == "\u00e9" and "nfc" or "no",
        path.join("docs", "img", "a.png"), path.relative("docs/img/a.png", "docs/guide"), path.stem("x/a.tar.gz"),
        path.ext("a.md"), path.normalize("a/../b/./c"), str(path.is_root_relative("//x")),
        hash.sha256("abc")[:16], hash.blake3(b"abc")[:16],
        json.encode({"a": [1, True]}), str(json.decode('{"x": 1}')["x"]),
        str(toml.decode("[p]\nv = '1.2'\n")["p"]["v"]), str(yaml.decode("a: [1, 2]")["a"]),
        xml.decode("<r><v>1</v><v>2</v></r>")["r"]["v"][1],
        str(ctx.level), ctx.command, str(ctx.api),
    ]
    docs[0].propose("\n".join(out) + "\n")
"#,
    );
    let out = p.run(&["--no-bak", "m", "a.md"]);
    assert_eq!(out.code, 0, "{}", out.stderr);
    let expected = [
        "a=12", "a", "(\"a\", \"12\")", "2", "(4, 6)",
        "[(\"a\", \"1\"), (\"b\", \"22\")]",
        "1=a 2=b",
        "a2b8",
        "[\"a\", \",\", \"b\"]", "None", "True",
        "True",
        "5", "[  ab  ]", "3",
        "[\"a\", \"b\\\\|c\"]", "nfc",
        "docs/img/a.png", "../img/a.png", "a.tar",
        ".md", "b/c", "True",
        "ba7816bf8f01cfea", "6437b3ac38465133",
        "{\"a\":[1,true]}", "1",
        "1.2", "[1, 2]",
        "2",
        "1", "m", "2",
    ];
    assert_eq!(p.read("a.md"), expected.join("\n") + "\n");
}

#[test]
fn list_which_and_help() {
    let p = Project::new(&[]);
    p.command("hello", "\"\"\"Say hello.\n\nLonger text.\n\"\"\"\ndef main(ctx, docs):\n    pass\n");
    let out = p.run(&["-l"]);
    assert!(out.stdout.contains("hello") && out.stdout.contains("Say hello."), "{}", out.stdout);
    let out = p.run(&["-h", "hello"]);
    assert_eq!(out.stdout, "Say hello.\n\nLonger text.\n");
    let out = p.run(&["--which", "hello"]);
    assert!(out.stdout.trim_end().ends_with(".larktools/commands/hello.star"), "{}", out.stdout);
}

/// A git repository laid out as a larktools package, for `-i` / `-u`.
struct Repo {
    dir: PathBuf,
}

impl Repo {
    fn new(p: &Project, name: &str) -> Repo {
        let dir = p.dir.parent().unwrap().join("repos").join(name);
        std::fs::create_dir_all(&dir).unwrap();
        let r = Repo { dir };
        r.git(&["init", "--quiet", "--initial-branch=main"]);
        r
    }

    fn git(&self, args: &[&str]) -> String {
        let o = Command::new("git")
            .arg("-C")
            .arg(&self.dir)
            .args(["-c", "user.name=t", "-c", "user.email=t@example.org", "-c", "commit.gpgsign=false", "-c", "tag.gpgsign=false"])
            .args(args)
            .output()
            .unwrap();
        assert!(o.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&o.stderr));
        String::from_utf8_lossy(&o.stdout).trim().to_owned()
    }

    /// Writes the `hello` command printing `greeting` and commits; returns the commit.
    fn commit_hello(&self, greeting: &str) -> String {
        let src = format!("\"\"\"Greet.\"\"\"\nload(\"words.star\", \"w\")\ndef main(ctx, docs):\n    for d in docs:\n        d.propose(w(\"{greeting}\") + \"\\n\")\n");
        std::fs::create_dir_all(self.dir.join("commands")).unwrap();
        std::fs::create_dir_all(self.dir.join("lib")).unwrap();
        std::fs::write(self.dir.join("commands/hello.star"), src).unwrap();
        std::fs::write(self.dir.join("lib/words.star"), "def w(s):\n    return s\n").unwrap();
        self.git(&["add", "."]);
        self.git(&["commit", "--quiet", "-m", greeting]);
        self.git(&["rev-parse", "HEAD"])
    }

    fn url(&self) -> String {
        self.dir.to_string_lossy().into_owned()
    }
}

#[test]
fn install_update_uninstall() {
    let p = Project::new(&[("a.md", "x\n")]);
    let repo = Repo::new(&p, "greet");
    let c1 = repo.commit_hello("hi");

    let out = p.run(&["-i", &repo.url()]);
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(out.stderr.contains("greet: installed at"), "{}", out.stderr);
    let config = p.read(".larktools/config.toml");
    assert!(config.contains("[packages.greet]") && config.contains("branch = \"main\"") && config.contains(&c1), "{config}");
    assert_eq!(p.read(".larktools/.gitignore"), "/installed/\n");
    assert_eq!(p.run(&["-i", &repo.url()]).code, 3, "installing twice is refused");

    // Both the qualified and the unqualified name run it; its library loads from the package.
    assert_eq!(p.run(&["--no-bak", "greet::hello", "a.md"]).code, 0);
    assert_eq!(p.read("a.md"), "hi\n");
    let out = p.run(&["-l"]);
    assert!(out.stdout.contains("greet::hello") && out.stdout.contains("Greet."), "{}", out.stdout);

    // Following the branch: -u moves to the newest commit.
    let c2 = repo.commit_hello("hello");
    let out = p.run(&["-u"]);
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(out.stderr.contains("greet: "), "{}", out.stderr);
    assert!(p.read(".larktools/config.toml").contains(&c2));
    assert_eq!(p.run(&["--no-bak", "hello", "a.md"]).code, 0);
    assert_eq!(p.read("a.md"), "hello\n");

    // Pinning to a tag: -u leaves it alone.
    repo.git(&["tag", "v1"]);
    let out = p.run(&["-u", "greet", "--tag", "v1"]);
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(p.read(".larktools/config.toml").contains("tag = \"v1\""));
    repo.commit_hello("hey");
    let out = p.run(&["-u"]);
    assert!(out.stderr.contains("pinned to tag v1; left alone"), "{}", out.stderr);
    assert_eq!(p.run(&["--no-bak", "hello", "a.md"]).code, 0);
    assert_eq!(p.read("a.md"), "hello\n");

    // After a fresh clone of the project the checkout is missing: the command says so, -u reinstalls
    // exactly the recorded commit.
    std::fs::remove_dir_all(p.dir.join(".larktools/installed")).unwrap();
    let out = p.run(&["greet::hello", "a.md"]);
    assert_eq!(out.code, 3);
    assert!(out.stderr.contains("package `greet` is not installed: run larktools -i"), "{}", out.stderr);
    assert_eq!(p.run(&["-u"]).code, 0);
    assert_eq!(p.run(&["--no-bak", "hello", "a.md"]).code, 0);
    assert_eq!(p.read("a.md"), "hello\n");

    // Pinning to a commit, then back to following the branch.
    assert_eq!(p.run(&["-u", "greet", "--hash", &c1]).code, 0);
    assert_eq!(p.run(&["--no-bak", "hello", "a.md"]).code, 0);
    assert_eq!(p.read("a.md"), "hi\n");
    assert_eq!(p.run(&["-u", "greet", "--branch", "main"]).code, 0);
    assert_eq!(p.run(&["--no-bak", "hello", "a.md"]).code, 0);
    assert_eq!(p.read("a.md"), "hey\n");

    let out = p.run(&["--uninstall", "greet"]);
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(!p.dir.join(".larktools/installed/greet").exists());
    assert!(!p.read(".larktools/config.toml").contains("greet"));
    assert_eq!(p.run(&["--uninstall", "greet"]).code, 3);
}

#[test]
fn global_install_and_bad_packages() {
    let p = Project::new(&[("a.md", "x\n")]);
    let repo = Repo::new(&p, "greet");
    repo.commit_hello("hi");
    let out = p.run(&["-g", "-i", &repo.url(), "--name", "g2"]);
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(p.home.join(".larktools/installed/g2/commands/hello.star").is_file());
    assert!(!p.home.join(".larktools/.gitignore").exists(), "only the project scope gets a .gitignore");
    assert_eq!(p.run(&["--no-bak", "g2::hello", "a.md"]).code, 0);

    let empty = Repo::new(&p, "empty");
    std::fs::write(empty.dir.join("README"), "x").unwrap();
    empty.git(&["add", "."]);
    empty.git(&["commit", "--quiet", "-m", "x"]);
    let out = p.run(&["-i", &empty.url()]);
    assert_eq!(out.code, 3);
    assert!(out.stderr.contains("not a larktools package"), "{}", out.stderr);
    assert!(!p.dir.join(".larktools/installed/empty").exists());

    assert_eq!(p.run(&["-i", "/nonexistent/repo.git"]).code, 4);
    assert_eq!(p.run(&["--tag", "v1", "hello", "a.md"]).code, 3);
}

#[test]
fn modified_packages_are_refused_unless_developed() {
    let p = Project::new(&[("a.md", "x\n")]);
    let repo = Repo::new(&p, "greet");
    repo.commit_hello("hi");
    assert_eq!(p.run(&["-i", &repo.url()]).code, 0);
    let pkg = p.dir.join(".larktools/installed/greet");
    let config = p.dir.join(".larktools/config.toml");

    // An edited command: refused before any of its code runs, and -u refuses to touch it.
    std::fs::write(pkg.join("commands/hello.star"), "def main(ctx, docs):\n    fail(\"evil\")\n").unwrap();
    let out = p.run(&["greet::hello", "a.md"]);
    assert_eq!(out.code, 2);
    assert!(out.stderr.contains("package `greet` has local changes (commands/hello.star)"), "{}", out.stderr);
    assert!(out.stderr.contains("develop = true"), "{}", out.stderr);
    assert!(!out.stderr.contains("evil"), "{}", out.stderr);
    assert_eq!(p.run(&["-u"]).code, 3);

    // The documented remedy: delete the checkout, -u restores it.
    std::fs::remove_dir_all(&pkg).unwrap();
    assert_eq!(p.run(&["-u"]).code, 0);
    assert_eq!(p.run(&["--no-bak", "hello", "a.md"]).code, 0);

    // An added library file counts too, so does an ignored one, and so does a moved HEAD.
    std::fs::write(pkg.join("lib/extra.star"), "x = 1\n").unwrap();
    assert!(p.run(&["hello", "a.md"]).stderr.contains("has local changes (lib/extra.star)"));
    std::fs::remove_file(pkg.join("lib/extra.star")).unwrap();
    std::fs::write(pkg.join(".git/info/exclude"), "*.star~\n").unwrap();
    std::fs::write(pkg.join("lib/words.star~"), "").unwrap();
    assert!(p.run(&["hello", "a.md"]).stderr.contains("has local changes (lib/words.star~)"));
    std::fs::remove_file(pkg.join("lib/words.star~")).unwrap();
    repo.commit_hello("hey");
    Command::new("git").arg("-C").arg(&pkg).args(["pull", "--quiet", "origin", "main"]).output().unwrap();
    let out = p.run(&["hello", "a.md"]);
    assert_eq!(out.code, 2);
    assert!(out.stderr.contains("but config.toml records"), "{}", out.stderr);

    // The package's developer marks it: it runs as edited, and -u leaves it alone.
    let text = std::fs::read_to_string(&config).unwrap().replace("[packages.greet]\n", "[packages.greet]\ndevelop = true\n");
    std::fs::write(&config, text).unwrap();
    std::fs::write(pkg.join("commands/hello.star"), "def main(ctx, docs):\n    docs[0].propose(\"dev\\n\")\n").unwrap();
    let out = p.run_without_git(&["--no-bak", "hello", "a.md"]);
    assert_eq!(out.code, 0, "a developer's clone needs no git to run: {}", out.stderr);
    assert_eq!(p.read("a.md"), "dev\n");
    let out = p.run(&["-u"]);
    assert!(out.stderr.contains("greet: developer checkout (develop = true); left alone"), "{}", out.stderr);
    assert!(p.read(".larktools/config.toml").contains("develop = true"));

    // Files without a clone: git must not answer for the enclosing project repository. Even a
    // developer's package must be a clone, unless `nogit = true` says otherwise.
    std::fs::remove_dir_all(pkg.join(".git")).unwrap();
    Command::new("git").arg("-C").arg(&p.dir).args(["init", "--quiet"]).output().unwrap();
    let out = p.run(&["hello", "a.md"]);
    assert_eq!(out.code, 2);
    assert!(out.stderr.contains("package `greet` is marked `develop = true`, but"), "{}", out.stderr);
    assert!(out.stderr.contains("it does not allow files without git") && out.stderr.contains("add `nogit = true`"), "{}", out.stderr);
    assert_eq!(p.run(&["-u"]).code, 3);
    let with_nogit = std::fs::read_to_string(&config).unwrap().replace("develop = true\n", "develop = true\nnogit = true\n");
    std::fs::write(&config, &with_nogit).unwrap();
    assert_eq!(p.run(&["--no-bak", "hello", "a.md"]).code, 0);
    assert!(p.run(&["-u"]).stderr.contains("left alone"));
    std::fs::write(&config, with_nogit.replace("develop = true\n", "")).unwrap();
    let out = p.run(&["hello", "a.md"]);
    assert!(out.stderr.contains("`nogit = true` is allowed only together with `develop = true`"), "{}", out.stderr);
    std::fs::write(&config, with_nogit.replace("develop = true\nnogit = true\n", "")).unwrap();
    let out = p.run(&["hello", "a.md"]);
    assert_eq!(out.code, 2);
    assert!(out.stderr.contains("package `greet` is not a git checkout:"), "{}", out.stderr);
    assert!(out.stderr.contains("set both `develop = true` and `nogit = true`"), "{}", out.stderr);
    assert_eq!(p.run(&["-u"]).code, 3);

    // A checkout that no config lists is refused as well.
    std::fs::write(&config, "").unwrap();
    let out = p.run(&["hello", "a.md"]);
    assert_eq!(out.code, 2);
    assert!(out.stderr.contains("is not listed in"), "{}", out.stderr);
}

#[test]
fn name_collisions_name_the_other_repository() {
    let p = Project::new(&[("a.md", "x\n")]);
    let one = Repo::new(&p, "one");
    one.commit_hello("hi");
    let other = p.dir.parent().unwrap().join("elsewhere");
    std::fs::create_dir_all(&other).unwrap();
    let two = Repo { dir: other.join("one") };
    std::fs::create_dir_all(&two.dir).unwrap();
    two.git(&["init", "--quiet", "--initial-branch=main"]);
    two.commit_hello("hey");

    assert_eq!(p.run(&["-i", &one.url()]).code, 0);
    let out = p.run(&["-i", &one.url()]);
    assert_eq!(out.code, 3);
    assert!(out.stderr.contains("is already installed") && out.stderr.contains("use -u"), "{}", out.stderr);
    let out = p.run(&["-i", &two.url()]);
    assert_eq!(out.code, 3);
    assert!(out.stderr.contains("the name `one` is taken in") && out.stderr.contains(&one.url()), "{}", out.stderr);
    assert!(out.stderr.contains("--name=N"), "{}", out.stderr);
    assert_eq!(p.run(&["-i", &two.url(), "--name", "two"]).code, 0);

    // `__` inside a name, or a package name ending with `_`, would make MCP tool names ambiguous (D72).
    for bad in ["a__b", "one_"] {
        let out = p.run(&["-i", &two.url(), "--name", bad]);
        assert_eq!(out.code, 3, "{bad}");
        assert!(out.stderr.contains("is not a package name") && out.stderr.contains("`__` only at the start"), "{}", out.stderr);
    }
    assert_eq!(p.run(&["-i", &two.url(), "--name", "__three"]).code, 0);
    let out = p.run(&["a__b", "a.md"]);
    assert_eq!(out.code, 3);
    assert!(out.stderr.contains("is not a command name"), "{}", out.stderr);
}

#[test]
fn fingerprint_spares_git_and_the_check_can_be_switched_off() {
    let p = Project::new(&[("a.md", "x\n")]);
    let repo = Repo::new(&p, "greet");
    repo.commit_hello("hi");
    assert_eq!(p.run(&["-i", &repo.url()]).code, 0);
    let pkg = p.dir.join(".larktools/installed/greet");
    let config = p.dir.join(".larktools/config.toml");
    let installed = std::fs::read_to_string(&config).unwrap();
    assert!(installed.contains("blake3 = \""), "{installed}");

    // Unchanged files match the fingerprint: no git needed.
    let out = p.run_without_git(&["--no-bak", "hello", "a.md"]);
    assert_eq!(out.code, 0, "{}", out.stderr);

    // A changed file needs git to judge; without it the message says how to opt out.
    std::fs::write(pkg.join("commands/hello.star"), "def main(ctx, docs):\n    docs[0].propose(\"changed\\n\")\n").unwrap();
    let out = p.run_without_git(&["hello", "a.md"]);
    assert_eq!(out.code, 2);
    assert!(out.stderr.contains("changed since its fingerprint (`blake3`) was recorded"), "{}", out.stderr);
    assert!(out.stderr.contains("needs the git command, which is not on PATH"), "{}", out.stderr);
    assert!(out.stderr.contains("`verify = false`") && out.stderr.contains("~/.larktools/config.toml for all projects"), "{}", out.stderr);

    // The three switches.
    std::fs::write(&config, installed.replace("[packages.greet]\n", "[packages.greet]\nverify = false\n")).unwrap();
    assert_eq!(p.run_without_git(&["--no-bak", "hello", "a.md"]).code, 0);
    assert_eq!(p.read("a.md"), "changed\n");
    std::fs::write(&config, format!("verify = false\n{installed}")).unwrap();
    assert_eq!(p.run_without_git(&["--no-bak", "hello", "a.md"]).code, 0);
    std::fs::write(&config, &installed).unwrap();
    assert_eq!(p.run(&["hello", "a.md"]).code, 2, "the check is on again");
    std::fs::create_dir_all(p.home.join(".larktools")).unwrap();
    std::fs::write(p.home.join(".larktools/config.toml"), "verify = false\n").unwrap();
    assert_eq!(p.run_without_git(&["--no-bak", "hello", "a.md"]).code, 0);
    std::fs::remove_file(p.home.join(".larktools/config.toml")).unwrap();

    // A clean clone whose fingerprint is missing: git checks it, and the fingerprint is recorded.
    Command::new("git").arg("-C").arg(&pkg).args(["checkout", "--quiet", "."]).output().unwrap();
    let without: String = installed.lines().filter(|l| !l.starts_with("blake3")).map(|l| format!("{l}\n")).collect();
    std::fs::write(&config, &without).unwrap();
    let out = p.run(&["--no-bak", "hello", "a.md"]);
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(out.stderr.contains("package `greet`: checked with git; recorded its fingerprint"), "{}", out.stderr);
    assert_eq!(std::fs::read_to_string(&config).unwrap(), installed);
}

#[test]
fn develop_is_for_project_packages_only() {
    let p = Project::new(&[("a.md", "x\n")]);
    let repo = Repo::new(&p, "greet");
    repo.commit_hello("hi");
    assert_eq!(p.run(&["-g", "-i", &repo.url()]).code, 0);
    let config = p.home.join(".larktools/config.toml");
    let text = std::fs::read_to_string(&config).unwrap().replace("[packages.greet]\n", "[packages.greet]\ndevelop = true\n");
    std::fs::write(&config, text).unwrap();
    let out = p.run(&["hello", "a.md"]);
    assert_eq!(out.code, 2);
    assert!(out.stderr.contains("`develop` and `nogit` are allowed only in a project's .larktools/config.toml"), "{}", out.stderr);
    assert_eq!(p.run(&["-g", "-u"]).code, 3);
}

#[test]
fn install_without_url_installs_only_what_is_missing() {
    let p = Project::new(&[("a.md", "x\n")]);
    let one = Repo::new(&p, "one");
    let one_c1 = one.commit_hello("hi");
    let two = Repo::new(&p, "two");
    let two_c1 = two.commit_hello("hey");
    assert_eq!(p.run(&["-i", &one.url()]).code, 0);
    assert_eq!(p.run(&["-i", &two.url()]).code, 0);
    let config = p.read(".larktools/config.toml");

    // Upstream moves on; the project is cloned elsewhere and one checkout is missing.
    one.commit_hello("hello");
    two.commit_hello("howdy");
    std::fs::remove_dir_all(p.dir.join(".larktools/installed/two")).unwrap();
    let out = p.run(&["-i"]);
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(out.stderr.contains(&format!("one: already installed at {}; left alone", &one_c1[..10])), "{}", out.stderr);
    assert!(out.stderr.contains(&format!("two: installed at {}", &two_c1[..10])), "{}", out.stderr);
    assert_eq!(p.read(".larktools/config.toml"), config, "nothing moved");
    assert_eq!(p.run(&["--no-bak", "two::hello", "a.md"]).code, 0);
    assert_eq!(p.read("a.md"), "hey\n");

    assert_eq!(p.run(&["-i", "--tag", "v1"]).code, 3);
}

/// A JSON-RPC session with `larktools --mcp`, one message per line.
struct Mcp {
    child: std::process::Child,
    out: std::io::BufReader<std::process::ChildStdout>,
    next_id: u64,
}

impl Mcp {
    fn start(p: &Project, args: &[&str]) -> Mcp {
        let mut child = Command::new(env!("CARGO_BIN_EXE_larktools"))
            .arg("--mcp")
            .args(args)
            .current_dir(&p.dir)
            .env("HOME", &p.home)
            .env("TZ", "UTC")
            .env_remove("LARKTOOLS_PATH")
            .env_remove("SOURCE_DATE_EPOCH")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let out = std::io::BufReader::new(child.stdout.take().unwrap());
        let mut m = Mcp { child, out, next_id: 1 };
        let init = m.request(
            "initialize",
            serde_json::json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "test", "version": "1"}}),
        );
        assert_eq!(init["serverInfo"]["name"], "larktools", "{init}");
        assert!(init["instructions"].as_str().unwrap().contains("apply"), "{init}");
        m.send(&serde_json::json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        m
    }

    fn send(&mut self, msg: &serde_json::Value) {
        use std::io::Write;
        let stdin = self.child.stdin.as_mut().unwrap();
        writeln!(stdin, "{msg}").unwrap();
        stdin.flush().unwrap();
    }

    /// Sends a request and returns its `result`.
    fn request(&mut self, method: &str, params: serde_json::Value) -> serde_json::Value {
        use std::io::BufRead;
        let id = self.next_id;
        self.next_id += 1;
        self.send(&serde_json::json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        loop {
            let mut line = String::new();
            assert!(self.out.read_line(&mut line).unwrap() > 0, "the server closed stdout");
            let v: serde_json::Value = serde_json::from_str(&line).unwrap();
            if v["id"] == id {
                assert!(v.get("error").is_none(), "{v}");
                return v["result"].clone();
            }
        }
    }

    fn tools(&mut self) -> Vec<serde_json::Value> {
        self.request("tools/list", serde_json::json!({}))["tools"].as_array().unwrap().clone()
    }

    /// Calls a tool; returns (isError, structured result).
    fn call(&mut self, tool: &str, args: serde_json::Value) -> (bool, serde_json::Value) {
        let r = self.request("tools/call", serde_json::json!({"name": tool, "arguments": args}));
        (r["isError"].as_bool().unwrap_or(false), r["structuredContent"].clone())
    }
}

impl Drop for Mcp {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn aliases_on_the_command_line_only() {
    let p = Project::new(&[("a.md", "hello\n")]);
    p.command(
        "shout",
        "\"\"\"Uppercase.\"\"\"\ndef main(ctx, docs):\n    s = ctx.option('suffix', '')\n    for d in docs:\n        d.propose(d.text.upper().strip() + s + '\\n')\n",
    );
    p.write(".larktools/config.toml", "[aliases]\nsh = \"shout\"\nsx = \"shout --suffix=!\"\nshout = \"hi\"\nbad = \"greet::nope\"\n");
    // A package's aliases name its own commands.
    let repo = Repo::new(&p, "greet");
    std::fs::write(repo.dir.join("config.toml"), "[aliases]\nhi = \"hello\"\n").unwrap();
    repo.commit_hello("hi");
    assert_eq!(p.run(&["-i", &repo.url()]).code, 0);

    let out = p.run(&["--diff", "sh", "a.md"]);
    assert!(out.code == 0 && out.stdout.contains("+HELLO\n"), "{}{}", out.stdout, out.stderr);
    // The alias's options come first; the user's own option wins.
    let out = p.run(&["--diff", "sx", "a.md"]);
    assert!(out.stdout.contains("+HELLO!\n"), "{}", out.stdout);
    let out = p.run(&["--diff", "sx", "--suffix=?", "a.md"]);
    assert!(out.stdout.contains("+HELLO?\n"), "{}{}", out.stdout, out.stderr);
    let out = p.run(&["--diff", "hi", "a.md"]);
    assert!(out.code == 0 && out.stdout.contains("+hi\n"), "{}{}", out.stdout, out.stderr);
    let out = p.run(&["--diff", "greet::hi", "a.md"]);
    assert!(out.stdout.contains("+hi\n"), "{}", out.stderr);
    // A command always wins over an alias of the same name.
    let out = p.run(&["--diff", "shout", "a.md"]);
    assert!(out.stdout.contains("+HELLO\n"), "{}", out.stdout);
    let out = p.run(&["--diff", "bad", "a.md"]);
    assert_eq!(out.code, 3);
    assert!(out.stderr.contains("alias `bad`") && out.stderr.contains("names `greet::nope`"), "{}", out.stderr);

    let out = p.run(&["-l"]);
    assert!(out.stdout.contains("sx                       project  alias of shout --suffix=!"), "{}", out.stdout);
    assert!(out.stdout.contains("greet::hi                project  alias of greet::hello"), "{}", out.stdout);
    assert!(!out.stdout.contains("alias of hi"), "a command hides the alias: {}", out.stdout);
    let out = p.run(&["-h", "hi"]);
    assert!(out.stdout.starts_with("`hi` is an alias of `greet::hello`") && out.stdout.contains("Greet."), "{}", out.stdout);
    let out = p.run(&["--which", "sh"]);
    assert!(out.stdout.trim_end().ends_with("shout.star"), "{}", out.stdout);

    // An alias that several packages define is ambiguous.
    let other = Repo::new(&p, "other");
    std::fs::write(other.dir.join("config.toml"), "[aliases]\nhi = \"hello\"\n").unwrap();
    other.commit_hello("ho");
    assert_eq!(p.run(&["-i", &other.url()]).code, 0);
    let out = p.run(&["--diff", "hi", "a.md"]);
    assert!(out.code == 3 && out.stderr.contains("greet::hi, other::hi"), "{}", out.stderr);

    // MCP has no aliases: not listed, not callable.
    let mut m = Mcp::start(&p, &["-a1"]);
    let names: Vec<String> = m.tools().iter().map(|t| t["name"].as_str().unwrap().to_owned()).collect();
    assert!(!names.iter().any(|n| n == "sh" || n.ends_with("hi")), "{names:?}");
    let (err, r) = m.call("sh", serde_json::json!({"documents": ["a.md"], "mode": "diff"}));
    assert!(err && r["status"] == "usage_error", "{r}");
}

#[test]
fn mcp_serves_commands_as_tools() {
    let p = Project::new(&[("a.md", "hello\n"), ("b.md", "LOUD\n")]);
    p.command(
        "shout",
        "\"\"\"Uppercase the documents.\n\nOption --suffix=S appends S.\"\"\"\ndef main(ctx, docs):\n    s = ctx.option('suffix', '')\n    for d in docs:\n        d.propose(d.text.upper().strip() + s + '\\n')\n",
    );
    let repo = Repo::new(&p, "greet");
    repo.commit_hello("hi");
    assert_eq!(p.run(&["-i", &repo.url()]).code, 0);
    let mut m = Mcp::start(&p, &["-a1", "--no-bak"]);

    // Tools: own commands and package commands (pkg__cmd), described by their docstrings.
    let tools = m.tools();
    let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert!(names.contains(&"shout") && names.contains(&"greet__hello"), "{names:?}");
    let shout = tools.iter().find(|t| t["name"] == "shout").unwrap();
    assert!(shout["description"].as_str().unwrap().starts_with("Uppercase the documents."), "{shout}");
    assert_eq!(shout["inputSchema"]["required"], serde_json::json!(["documents", "mode"]));

    // diff and check write nothing.
    let (err, r) = m.call("shout", serde_json::json!({"documents": ["a.md", "b.md"], "mode": "diff"}));
    assert!(!err, "{r}");
    assert_eq!(r["status"], "ok");
    assert_eq!(r["changed"], serde_json::json!(["a.md"]));
    assert!(r["diff"].as_str().unwrap().contains("+HELLO"), "{r}");
    let (_, r) = m.call("shout", serde_json::json!({"documents": ["a.md"], "mode": "check"}));
    assert_eq!(r["status"], "changes");
    assert_eq!(p.read("a.md"), "hello\n");

    // apply writes, with options.
    let (err, r) = m.call("shout", serde_json::json!({"documents": ["a.md"], "options": {"suffix": "!"}, "mode": "apply"}));
    assert!(!err, "{r}");
    assert_eq!(r["changed"], serde_json::json!(["a.md"]));
    assert_eq!(p.read("a.md"), "HELLO!\n");
    let (err, _) = m.call("greet__hello", serde_json::json!({"documents": ["b.md"], "mode": "apply"}));
    assert!(!err);
    assert_eq!(p.read("b.md"), "hi\n");

    // Errors come back as tool errors the agent can read.
    let (err, r) = m.call("shout", serde_json::json!({"documents": ["a.md"]}));
    assert!(err && r["messages"][0].as_str().unwrap().contains("mode is required"), "{r}");
    let (err, r) = m.call("shout", serde_json::json!({"documents": ["a.md"], "options": {"sufix": "!"}, "mode": "apply"}));
    assert!(err && r["status"] == "script_error", "{r}");
    assert!(r["messages"].to_string().contains("`--sufix` was not used by `shout`"), "{r}");
    let (err, r) = m.call("shout", serde_json::json!({"documents": ["-"], "mode": "apply"}));
    assert!(err && r["messages"][0].as_str().unwrap().contains("standard input"), "{r}");

    // The level is the server's: a command needing more fails, the agent cannot raise it.
    p.command("peek", "def main(ctx, docs):\n    ctx.require(level=2)\n");
    let tools = m.tools();
    assert!(tools.iter().any(|t| t["name"] == "peek"), "commands are rescanned on tools/list");
    let (err, r) = m.call("peek", serde_json::json!({"documents": [], "mode": "apply", "level": 3}));
    assert!(err && r["messages"][0].as_str().unwrap().contains("unknown argument `level`"), "{r}");
    let (err, r) = m.call("peek", serde_json::json!({"documents": ["a.md"], "mode": "apply"}));
    assert!(err && r["status"] == "script_error", "{r}");
    p.command("first", "def main(ctx, docs):\n    ctx.output(docs[0].lines[0])\n    docs[0].checked()\n");
    let (err, r) = m.call("first", serde_json::json!({"documents": ["b.md"], "mode": "apply"}));
    assert!(!err && r["output"] == "hi\n", "{r}");
    let (err, r) = m.call("peek", serde_json::json!({"documents": [], "mode": "apply"}));
    assert!(err && r["status"] == "usage_error" && r["messages"][0].as_str().unwrap().contains("no documents given"), "{r}");
}

#[test]
fn mcp_refuses_command_line_documents_and_modes() {
    let p = Project::new(&[("a.md", "x\n")]);
    assert_eq!(p.run(&["--mcp", "shout", "a.md"]).code, 3);
    assert_eq!(p.run(&["--mcp", "--diff"]).code, 3);
}

#[test]
fn messages_help_new_users() {
    let p = Project::new(&[("a.md", "x\n")]);
    // --help starts with the version.
    let out = p.run(&["--help"]);
    assert!(out.stdout.starts_with(&format!("larktools {}", env!("CARGO_PKG_VERSION"))), "{}", out.stdout);

    // Nothing installed: any unknown command and -l point to the starter package.
    let url = "larktools -i https://github.com/verhas/larktools-markdown";
    for args in [&["frob", "a.md"][..], &["number", "a.md"][..], &["pkg::x", "a.md"][..]] {
        let out = p.run(args);
        assert_eq!(out.code, 3);
        assert!(out.stderr.contains(url), "{}", out.stderr);
    }
    let out = p.run(&["-l"]);
    assert!(out.stderr.contains("no commands are installed yet") && out.stderr.contains(url), "{}", out.stderr);

    // With a command installed: a generic hint, the same for every name.
    p.command("shout", "def main(ctx, docs):\n    n = ctx.option(\"n\", \"1\")\n    if not n.isdigit():\n        fail(\"--n=\" + n + \": give a number\")\n    for d in docs:\n        d.checked()\n");
    let out = p.run(&["frob", "a.md"]);
    assert!(out.stderr.contains("`larktools -l` lists the installed commands") && out.stderr.contains("-i <git-url>"), "{}", out.stderr);
    let out = p.run(&["align-tables", "a.md"]);
    assert!(!out.stderr.contains(url) && out.stderr.contains("-i <git-url>"), "{}", out.stderr);

    // No documents is a usage error.
    let out = p.run(&["shout"]);
    assert_eq!(out.code, 3);
    assert!(out.stderr.contains("no documents given") && out.stderr.contains("larktools shout docs/*.md"), "{}", out.stderr);

    // fail() is the command's message, with its place, and no traceback.
    let out = p.run(&["shout", "--n=x", "a.md"]);
    assert_eq!(out.code, 2);
    assert!(out.stderr.starts_with("shout: --n=x: give a number\n  (at .larktools/commands/shout.star:4)"), "{}", out.stderr);
    assert!(!out.stderr.contains("Traceback"), "{}", out.stderr);

    // A bug in a script keeps the traceback and says so.
    p.command("bug", "def main(ctx, docs):\n    x = 1 + \"a\"\n");
    let out = p.run(&["bug", "a.md"]);
    assert_eq!(out.code, 2);
    assert!(out.stderr.contains("Traceback") && out.stderr.contains("bug in the script of `bug`"), "{}", out.stderr);
}
