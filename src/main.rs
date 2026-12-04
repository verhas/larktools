//! The `larktools` command line: a thin shell around the library.
//!
//! larktools' own options come before the command name; everything after it belongs to the script
//! (spec §3.1, D18, D24).

use std::process::ExitCode;

use clap::Parser;

use std::path::PathBuf;

use larktools::exit;
use larktools::fs::DiskFs;
use larktools::lookup::{self, Environment};
use larktools::packages::{Op, Track};
use larktools::run::{Io, Mode, Request};
use larktools::script::state::OptValue;
use larktools::time::Time;

#[derive(Parser)]
#[command(
    name = "larktools",
    version,
    about = "Run sandboxed, user-managed Starlark scripts that edit text documents",
    help_template = "{name} {version}\n{about}\n\n{usage-heading} {usage}\n\n{all-args}{after-help}",
    disable_help_flag = true
)]
struct Cli {
    /// Access level granted to the script: 1 the documents, 2 also read project files, 3 also list them.
    #[arg(short = 'a', value_name = "LEVEL", default_value_t = 1, value_parser = clap::value_parser!(u8).range(1..=3))]
    access: u8,
    /// Show the changes as a unified diff; write nothing.
    #[arg(long, conflicts_with = "check")]
    diff: bool,
    /// Write nothing; exit 1 if any document would change.
    #[arg(long)]
    check: bool,
    /// When some documents failed, still write the proposals of the others.
    #[arg(long)]
    partial: bool,
    /// Always write a .bak copy before changing a file.
    #[arg(long, conflicts_with = "no_bak")]
    bak: bool,
    /// Never write a .bak copy.
    #[arg(long)]
    no_bak: bool,
    /// Set the run's time (ctx.now) to an RFC 3339 time instead of the clock; SOURCE_DATE_EPOCH
    /// does the same. Under --check, stored document times still win.
    #[arg(long, value_name = "TIME")]
    now: Option<String>,
    /// Package operations act on the user directory (~/.larktools) instead of the project.
    #[arg(short = 'g', long)]
    global: bool,
    /// Install a package from a git URL; without one, install the packages config.toml lists that are
    /// missing, at the recorded commits.
    #[arg(short = 'i', long, value_name = "URL", num_args = 0..=1, default_missing_value = "")]
    install: Option<String>,
    /// Update installed packages.
    #[arg(short = 'u', long)]
    update: bool,
    /// With -i or -u: follow this branch (the default: the repository's default branch).
    #[arg(long, value_name = "B", conflicts_with_all = ["tag", "hash"])]
    branch: Option<String>,
    /// With -i or -u: pin to this tag.
    #[arg(long, value_name = "T", conflicts_with = "hash")]
    tag: Option<String>,
    /// With -i or -u: pin to this commit hash.
    #[arg(long, value_name = "SHA")]
    hash: Option<String>,
    /// With -i: the package name, instead of the URL's last segment.
    #[arg(long, value_name = "N")]
    name: Option<String>,
    /// Remove an installed package.
    #[arg(long, value_name = "PACKAGE")]
    uninstall: Option<String>,
    /// List the commands.
    #[arg(short = 'l', long)]
    list: bool,
    /// Show the file that would run for a command.
    #[arg(long, value_name = "COMMAND")]
    which: Option<String>,
    /// Serve the commands as MCP tools on stdio.
    #[arg(long)]
    mcp: bool,
    /// Show this help, or a command's docstring.
    #[arg(short = 'h', long, value_name = "COMMAND", num_args = 0..=1)]
    help: Option<Option<String>>,
    /// The command, its options (--key=value, --flag) and the documents.
    #[arg(trailing_var_arg = true, value_name = "COMMAND [ARGS]...")]
    rest: Vec<String>,
}

/// Script options and documents, as they follow the command name.
type ScriptArgs = (Vec<(String, OptValue)>, Vec<String>);

/// Splits what follows the command name into script options and documents (D18).
fn script_args(args: &[String]) -> Result<ScriptArgs, String> {
    let mut options = Vec::new();
    let mut documents = Vec::new();
    let mut only_documents = false;
    for a in args {
        if only_documents || a == "-" || !a.starts_with("--") {
            documents.push(a.clone());
        } else if a == "--" {
            only_documents = true;
        } else {
            let body = &a[2..];
            let (name, value) = match body.split_once('=') {
                Some((n, v)) => (n, OptValue::Value(v.to_owned())),
                None => (body, OptValue::Flag),
            };
            if name.is_empty() {
                return Err(format!("{a}: an option needs a name"));
            }
            options.push((name.to_owned(), value));
        }
    }
    Ok((options, documents))
}

/// The run's time: `--now`, else `SOURCE_DATE_EPOCH`, else the clock (D60).
fn run_time(now: Option<&str>) -> Result<Time, String> {
    if let Some(t) = now {
        return Time::parse(t).map_err(|e| format!("--now: {e}"));
    }
    match std::env::var("SOURCE_DATE_EPOCH") {
        Ok(s) if !s.is_empty() => Time::from_epoch_text(&s).map_err(|e| format!("SOURCE_DATE_EPOCH: {e}")),
        _ => Ok(Time::now()),
    }
}

fn usage(message: impl std::fmt::Display) -> ExitCode {
    eprintln!("larktools: {message}");
    ExitCode::from(exit::USAGE)
}

fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from)
}

fn environment() -> Result<Environment, String> {
    let cwd = std::env::current_dir().map_err(|e| e.to_string())?;
    let root = DiskFs::discover(&cwd).map_err(|e| e.to_string())?.root().to_path_buf();
    Ok(Environment { root, home: home(), larktools_path: std::env::var_os("LARKTOOLS_PATH") })
}

/// `--mcp -aN`: serve the commands as MCP tools on stdio (spec §9).
fn mcp(cli: &Cli) -> ExitCode {
    if !cli.rest.is_empty() {
        return usage(format!("--mcp takes no command or documents; the agent names them per call: {:?}", cli.rest));
    }
    if cli.diff || cli.check {
        return usage("--mcp: the agent chooses apply, diff or check per call (D37); give no --diff or --check");
    }
    if let Some(t) = &cli.now
        && let Err(e) = Time::parse(t)
    {
        return usage(format!("--now: {e}"));
    }
    let cwd = match std::env::current_dir() {
        Ok(d) => d,
        Err(e) => return usage(e),
    };
    let bak = if cli.bak {
        Some(true)
    } else if cli.no_bak {
        Some(false)
    } else {
        None
    };
    let config = larktools::mcp::Config {
        cwd,
        home: home(),
        larktools_path: std::env::var_os("LARKTOOLS_PATH"),
        level: cli.access,
        now: cli.now.clone(),
        bak,
        partial: cli.partial,
    };
    match larktools::mcp::serve(config) {
        Ok(()) => ExitCode::from(exit::OK),
        Err(e) => {
            eprintln!("larktools: --mcp: {e}");
            ExitCode::from(exit::FILE)
        }
    }
}

/// `-l`, `--which`, `-h COMMAND`: the commands as larktools would find them.
fn inspect(cli: &Cli) -> Option<ExitCode> {
    let wants = cli.list || cli.which.is_some() || matches!(cli.help, Some(Some(_)));
    if !wants {
        return None;
    }
    let scopes = match environment().and_then(|e| lookup::scopes(&e).map_err(|e| e.to_string())) {
        Ok(s) => s,
        Err(e) => return Some(usage(e)),
    };
    if cli.list {
        let commands = lookup::list_commands(&scopes);
        if commands.is_empty() {
            eprintln!("larktools: {}", lookup::starter_hint());
        }
        for (name, label, file) in commands {
            let summary = std::fs::read_to_string(&file)
                .ok()
                .and_then(|s| lookup::docstring(&s))
                .and_then(|d| d.lines().next().map(str::to_owned))
                .unwrap_or_default();
            println!("{name:<24} {label:<8} {summary}");
        }
        let (aliases, errors) = lookup::list_aliases(&scopes);
        for e in errors {
            eprintln!("larktools: {e}");
        }
        for a in aliases {
            println!("{:<24} {:<8} alias of {}", a.name, a.scope.label, a.target());
        }
        return Some(ExitCode::from(exit::OK));
    }
    let name = cli.which.clone().or_else(|| cli.help.clone().flatten()).unwrap_or_default();
    let (found, alias) = match lookup::resolve(&scopes, &name, true) {
        Ok(r) => (r.command, r.alias),
        Err(e) => return Some(usage(e)),
    };
    if let Some(a) = &alias
        && cli.which.is_none()
    {
        println!("`{name}` is an alias of `{}` ({})\n", a.target(), a.file.display());
    }
    if cli.which.is_some() {
        println!("{}", found.file.display());
    } else {
        let doc = std::fs::read_to_string(&found.file).ok().and_then(|s| lookup::docstring(&s));
        match doc {
            Some(d) => println!("{}", d.trim_end()),
            None => println!("{}: no docstring ({})", found.name, found.file.display()),
        }
    }
    Some(ExitCode::from(exit::OK))
}

/// `-i`, `-u`, `--uninstall` (spec §8).
fn packages(cli: &Cli) -> Option<ExitCode> {
    let track = match (&cli.branch, &cli.tag, &cli.hash) {
        (Some(b), _, _) => Some(Track::Branch(b.clone())),
        (_, Some(t), _) => Some(Track::Tag(t.clone())),
        (_, _, Some(c)) => Some(Track::Hash(c.clone())),
        _ => None,
    };
    let op = if let Some(url) = &cli.install {
        if !cli.rest.is_empty() {
            return Some(usage(format!("-i takes one URL; unexpected {:?}", cli.rest)));
        }
        if url.is_empty() {
            if track.is_some() || cli.name.is_some() {
                return Some(usage("-i without a URL installs what config.toml records; --branch, --tag, --hash and --name need a URL"));
            }
            Op::InstallListed
        } else {
            Op::Install { url: url.clone(), name: cli.name.clone(), track }
        }
    } else if cli.update {
        // Options after the package names end up among them (spec §3.1: `-u [PACKAGE]... [--tag=T]`).
        let mut names = Vec::new();
        let mut track = track;
        let mut args = cli.rest.iter();
        while let Some(a) = args.next() {
            let (key, inline) = match a.split_once('=') {
                Some((k, v)) => (k, Some(v.to_owned())),
                None => (a.as_str(), None),
            };
            if !matches!(key, "--branch" | "--tag" | "--hash") {
                if a.starts_with('-') {
                    return Some(usage(format!("-u: unexpected {a}")));
                }
                names.push(a.clone());
                continue;
            }
            let Some(v) = inline.or_else(|| args.next().cloned()) else {
                return Some(usage(format!("{key} needs a value")));
            };
            if track.is_some() {
                return Some(usage("give only one of --branch, --tag, --hash"));
            }
            track = Some(match key {
                "--branch" => Track::Branch(v),
                "--tag" => Track::Tag(v),
                _ => Track::Hash(v),
            });
        }
        Op::Update { names, track }
    } else if let Some(name) = &cli.uninstall {
        Op::Uninstall { name: name.clone() }
    } else {
        if track.is_some() || cli.name.is_some() || cli.global {
            return Some(usage("--branch, --tag, --hash, --name and -g go with -i, -u or --uninstall"));
        }
        return None;
    };
    if cli.name.is_some() && cli.install.is_none() {
        return Some(usage("--name goes with -i"));
    }
    let (scope, project) = if cli.global {
        match home() {
            Some(h) => (h.join(".larktools"), false),
            None => return Some(usage("-g: no home directory (HOME is not set)")),
        }
    } else {
        match environment() {
            Ok(e) => (e.root.join(".larktools"), true),
            Err(e) => return Some(usage(e)),
        }
    };
    let mut stderr = std::io::stderr();
    Some(match larktools::packages::run(&op, &scope, project, &mut stderr) {
        Ok(()) => ExitCode::from(exit::OK),
        Err(e) => {
            eprintln!("larktools: {}", e.message);
            ExitCode::from(e.code)
        }
    })
}

fn main() -> ExitCode {
    let cli = match Cli::try_parse() {
        Ok(c) => c,
        Err(e) => {
            let code = match e.kind() {
                clap::error::ErrorKind::DisplayHelp | clap::error::ErrorKind::DisplayVersion => exit::OK,
                _ => exit::USAGE,
            };
            let _ = e.print();
            return ExitCode::from(code);
        }
    };
    if let Some(None) = cli.help {
        use clap::CommandFactory;
        let _ = Cli::command().print_help();
        return ExitCode::from(exit::OK);
    }
    if let Some(code) = inspect(&cli) {
        return code;
    }
    if let Some(code) = packages(&cli) {
        return code;
    }
    if cli.mcp {
        return mcp(&cli);
    }
    let Some((command, args)) = cli.rest.split_first() else {
        return usage("no command given; see larktools -h, and larktools -l for the commands");
    };
    let (options, documents) = match script_args(args) {
        Ok(x) => x,
        Err(e) => return usage(e),
    };
    let now = match run_time(cli.now.as_deref()) {
        Ok(t) => t,
        Err(e) => return usage(e),
    };
    let cwd = match std::env::current_dir() {
        Ok(d) => d,
        Err(e) => return usage(e),
    };
    let mode = if cli.check {
        Mode::Check
    } else if cli.diff {
        Mode::Diff
    } else {
        Mode::Apply
    };
    let bak = if cli.bak {
        Some(true)
    } else if cli.no_bak {
        Some(false)
    } else {
        None
    };
    let request = Request {
        cwd,
        home: home(),
        larktools_path: std::env::var_os("LARKTOOLS_PATH"),
        command: command.clone(),
        options,
        documents,
        level: cli.access,
        mode,
        partial: cli.partial,
        bak,
        now,
        expand_globs: cfg!(windows),
        aliases: true,
    };
    let (mut stdin, mut stdout, mut stderr) = (std::io::stdin(), std::io::stdout(), std::io::stderr());
    let mut io = Io { stdin: &mut stdin, stdout: &mut stdout, stderr: &mut stderr };
    ExitCode::from(larktools::run::run(&request, &mut io))
}
