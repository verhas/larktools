//! larktools: run sandboxed, user-managed Starlark commands that propose new content for documents.
//!
//! The CLI (`src/main.rs`) and the MCP server are thin adapters over this library (spec §11).

pub mod data;
pub mod exit;
pub mod fs;
pub mod glob;
pub mod lang;
pub mod script;
pub mod time;
pub mod lookup;
pub mod mcp;
pub mod packages;
pub mod run;
