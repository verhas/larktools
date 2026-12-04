//! `larktools --mcp -aN`: the MCP server on stdio (spec §9, D31, D37).
//!
//! Each command is a tool: `ft`, or `pkg__ft` for `pkg::ft` (MCP tool names allow no `:`), described
//! by its docstring. The commands are looked up again on every `tools/list` and `tools/call`, so a
//! command added or installed while the server runs is served without a restart. A call runs exactly
//! what the command line would run ([`crate::run::run_report`]); the level is the one the server was
//! started with, and the agent cannot ask for more.

use std::collections::HashSet;
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;

use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, Implementation, JsonObject, ListToolsResult,
    PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData, RoleServer, ServerHandler, ServiceExt};
use serde_json::{Value, json};

use crate::exit;
use crate::fs::DiskFs;
use crate::lookup::{self, Environment};
use crate::run::{self, Io, Mode, Request};
use crate::script::state::OptValue;
use crate::time::Time;

const INSTRUCTIONS: &str = "larktools runs the user's commands: sandboxed Starlark scripts that edit \
text documents (number chapters, align tables, …). Each tool is one command; its description is the \
command's documentation. Pass the documents (paths relative to the project, or absolute), the \
command's options, and the mode the user asked for: `apply` writes the changed documents, `diff` shows \
the changes as a unified diff and writes nothing, `check` reports which documents would change. When \
the user did not say, ask, or use `diff` to show what would happen. The result lists the changed \
documents, the diff, and the command's messages; a failed run (`status` other than ok or changes) \
writes nothing unless the server was started with --partial.";

/// What the server was started with; fixed for the session.
#[derive(Debug, Clone)]
pub struct Config {
    /// The directory the server runs in: the project is found from it, documents are relative to it.
    pub cwd: PathBuf,
    pub home: Option<PathBuf>,
    pub larktools_path: Option<OsString>,
    /// `-aN`: the access level granted to every call (D31).
    pub level: u8,
    /// `--now` given to the server; otherwise each call takes `SOURCE_DATE_EPOCH` or the clock.
    pub now: Option<String>,
    pub bak: Option<bool>,
    pub partial: bool,
}

pub struct Server {
    config: Arc<Config>,
}

/// One command served as a tool.
struct Entry {
    tool: String,
    command: String,
    file: PathBuf,
}

/// The tool name of a command: `::` is not allowed in MCP tool names.
pub fn tool_name(command: &str) -> String {
    command.replace("::", "__")
}

impl Server {
    pub fn new(config: Config) -> Self {
        Server { config: Arc::new(config) }
    }

    /// The commands as the command line would find them, in lookup order; a tool name that an
    /// earlier command already has is left out.
    fn entries(&self) -> Result<Vec<Entry>, String> {
        let c = &self.config;
        let root = DiskFs::discover(&c.cwd).map_err(|e| e.to_string())?.root().to_path_buf();
        let env = Environment { root, home: c.home.clone(), larktools_path: c.larktools_path.clone() };
        let scopes = lookup::scopes(&env).map_err(|e| e.to_string())?;
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for (command, _, file) in lookup::list_commands(&scopes) {
            let tool = tool_name(&command);
            if seen.insert(tool.clone()) {
                out.push(Entry { tool, command, file });
            }
        }
        Ok(out)
    }

    fn tool(entry: &Entry) -> Tool {
        let doc = std::fs::read_to_string(&entry.file).ok().and_then(|s| lookup::docstring(&s));
        let description = match doc {
            Some(d) => format!("{d}\n\n(larktools command `{}`.)", entry.command),
            None => format!("larktools command `{}` (it has no docstring).", entry.command),
        };
        Tool::new(entry.tool.clone(), description, input_schema()).with_title(format!("larktools {}", entry.command))
    }

    fn call(&self, params: &CallToolRequestParams) -> Result<CallToolResult, String> {
        let entries = self.entries()?;
        let Some(entry) = entries.iter().find(|e| e.tool == params.name) else {
            return Err(format!("no command for the tool `{}`; list the tools again", params.name));
        };
        let empty = JsonObject::new();
        let args = params.arguments.as_ref().unwrap_or(&empty);
        let mode = match args.get("mode").and_then(Value::as_str) {
            Some("apply") => Mode::Apply,
            Some("diff") => Mode::Diff,
            Some("check") => Mode::Check,
            Some(other) => return Err(format!("mode must be apply, diff or check, not {other:?}")),
            None => return Err("mode is required: apply, diff or check, as the user asked".to_owned()),
        };
        let documents = match args.get("documents") {
            None => Vec::new(),
            Some(Value::Array(items)) => {
                let mut out = Vec::new();
                for d in items {
                    match d.as_str() {
                        Some("-") => return Err("documents: `-` (standard input) is not available over MCP".to_owned()),
                        Some(s) => out.push(s.to_owned()),
                        None => return Err(format!("documents must be paths (strings), not {d}")),
                    }
                }
                out
            }
            Some(other) => return Err(format!("documents must be a list of paths, not {other}")),
        };
        let options = options(args.get("options"))?;
        if let Some(unknown) = args.keys().find(|k| !matches!(k.as_str(), "mode" | "documents" | "options")) {
            return Err(format!("unknown argument `{unknown}`: the arguments are documents, options and mode"));
        }
        let c = &self.config;
        let now = run_time(c.now.as_deref())?;
        let request = Request {
            cwd: c.cwd.clone(),
            home: c.home.clone(),
            larktools_path: c.larktools_path.clone(),
            command: entry.command.clone(),
            options,
            documents,
            level: c.level,
            mode,
            partial: c.partial,
            bak: c.bak,
            now,
            // Documents over MCP are paths on every OS: no shell is involved (spec §9).
            expand_globs: false,
            // Aliases are for people typing commands; agents use the full names (D79).
            aliases: false,
        };
        let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
        let mut stdin = std::io::empty();
        let mut io = Io { stdin: &mut stdin, stdout: &mut stdout, stderr: &mut stderr };
        let report = run::run_report(&request, &mut io);
        Ok(result(mode, &report, &stdout, &stderr))
    }
}

/// The input schema every tool shares (spec §9).
fn input_schema() -> JsonObject {
    let schema = json!({
        "type": "object",
        "properties": {
            "documents": {
                "type": "array",
                "items": {"type": "string"},
                "minItems": 1,
                "description": "Paths of the documents to process, relative to the project directory the server runs in, or absolute."
            },
            "options": {
                "type": "object",
                "additionalProperties": {"type": ["string", "boolean"]},
                "description": "The command's options, named as on the command line without the leading `--`: {\"start\": \"3\", \"remove\": true}. Values are strings, as typed on the command line (a list is comma-separated); true is an option given without a value; false leaves it out."
            },
            "mode": {
                "type": "string",
                "enum": ["apply", "diff", "check"],
                "description": "What the user asked for: apply writes the changed documents; diff shows the changes as a unified diff and writes nothing; check reports which documents would change and writes nothing."
            }
        },
        "required": ["documents", "mode"],
        "additionalProperties": false
    });
    match schema {
        Value::Object(m) => m,
        _ => unreachable!("an object"),
    }
}

/// The `options` argument as the command line would give them.
fn options(value: Option<&Value>) -> Result<Vec<(String, OptValue)>, String> {
    let Some(value) = value else { return Ok(Vec::new()) };
    let Value::Object(map) = value else {
        return Err(format!("options must be an object of name: value, not {value}"));
    };
    let mut out = Vec::new();
    for (name, v) in map {
        let name = name.strip_prefix("--").unwrap_or(name);
        if name.is_empty() || name.starts_with('-') || name.contains('=') {
            return Err(format!("options: {name:?} is not an option name"));
        }
        match v {
            Value::Bool(true) => out.push((name.to_owned(), OptValue::Flag)),
            Value::Bool(false) | Value::Null => {}
            Value::String(s) => out.push((name.to_owned(), OptValue::Value(s.clone()))),
            Value::Number(n) => out.push((name.to_owned(), OptValue::Value(n.to_string()))),
            other => {
                return Err(format!(
                    "options.{name}: give a string (a list is comma-separated, as on the command line), not {other}"
                ));
            }
        }
    }
    Ok(out)
}

/// The run's time, as on the command line (D60).
fn run_time(now: Option<&str>) -> Result<Time, String> {
    if let Some(t) = now {
        return Time::parse(t).map_err(|e| format!("--now: {e}"));
    }
    match std::env::var("SOURCE_DATE_EPOCH") {
        Ok(s) if !s.is_empty() => Time::from_epoch_text(&s).map_err(|e| format!("SOURCE_DATE_EPOCH: {e}")),
        _ => Ok(Time::now()),
    }
}

fn status(code: u8) -> &'static str {
    match code {
        exit::OK => "ok",
        exit::CHANGES => "changes",
        exit::SCRIPT => "script_error",
        exit::USAGE => "usage_error",
        _ => "file_error",
    }
}

/// The tool result: `status`, `exit_code`, `changed`, `output` (what the command wrote with
/// `ctx.output`, D78), `diff` (mode diff), `messages` (what the command line prints on stderr:
/// warnings, errors, `updated` lines).
fn result(mode: Mode, report: &run::Report, stdout: &[u8], stderr: &[u8]) -> CallToolResult {
    let messages: Vec<String> = String::from_utf8_lossy(stderr).lines().map(str::to_owned).collect();
    let mut value = json!({
        "status": status(report.code),
        "exit_code": report.code,
        "changed": report.changed,
        "messages": messages,
    });
    if !report.output.is_empty() {
        value["output"] = Value::String(report.output.clone());
    }
    if mode == Mode::Diff {
        value["diff"] = Value::String(String::from_utf8_lossy(stdout).into_owned());
    }
    if report.code >= exit::SCRIPT { CallToolResult::structured_error(value) } else { CallToolResult::structured(value) }
}

impl ServerHandler for Server {
    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        match self.entries() {
            Ok(entries) => Ok(ListToolsResult::with_all_items(entries.iter().map(Server::tool).collect())),
            Err(e) => Err(ErrorData::internal_error(format!("larktools: {e}"), None)),
        }
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let result = match self.call(&request) {
            Ok(r) => r,
            Err(e) => CallToolResult::structured_error(json!({
                "status": "usage_error",
                "exit_code": exit::USAGE,
                "changed": [],
                "messages": [format!("larktools: {e}")],
            })),
        };
        Ok(result.into())
    }

    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("larktools", env!("CARGO_PKG_VERSION")))
            .with_instructions(INSTRUCTIONS)
    }
}

/// Serves MCP on stdin/stdout until the client disconnects.
pub fn serve(config: Config) -> anyhow::Result<()> {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    runtime.block_on(async {
        let service = Server::new(config).serve(rmcp::transport::stdio()).await?;
        service.waiting().await?;
        anyhow::Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_names_and_options() {
        assert_eq!(tool_name("markdown::ft"), "markdown__ft");
        assert_eq!(tool_name("number"), "number");
        let opts = options(Some(&json!({"start": "3", "--remove": true, "dry": false, "n": 2}))).unwrap();
        assert_eq!(
            opts,
            vec![
                ("start".to_owned(), OptValue::Value("3".into())),
                ("remove".to_owned(), OptValue::Flag),
                ("n".to_owned(), OptValue::Value("2".into())),
            ]
        );
        assert!(options(Some(&json!({"list": ["a", "b"]}))).unwrap_err().contains("comma-separated"));
        assert!(options(Some(&json!(["x"]))).is_err());
    }
}
