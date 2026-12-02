//! The `larktools` command line: a thin shell around the library.
//!
//! larktools' own options come before the command name; everything after it belongs to the script
//! (spec §3.1, D18, D24).

use std::process::ExitCode;

use clap::Parser;

use larktools::exit;

#[derive(Parser)]
#[command(
    name = "larktools",
    version,
    about = "Run sandboxed, user-managed Starlark scripts that edit text documents",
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
    /// Install a package from a git URL.
    #[arg(short = 'i', long, value_name = "URL")]
    install: Option<String>,
    /// Update installed packages.
    #[arg(short = 'u', long)]
    update: bool,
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

fn main() -> ExitCode {
    let cli = Cli::parse();
    if let Some(None) = cli.help {
        use clap::CommandFactory;
        let _ = Cli::command().print_help();
        return ExitCode::from(exit::OK);
    }
    eprintln!("larktools {}: not implemented yet (access {}, args {:?})", env!("CARGO_PKG_VERSION"), cli.access, cli.rest);
    ExitCode::from(exit::USAGE)
}
