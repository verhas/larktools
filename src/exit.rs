//! Exit codes (spec §10, D26): stable once released.

/// Success: changes applied, or nothing to change.
pub const OK: u8 = 0;
/// `--check`: a document would change.
pub const CHANGES: u8 = 1;
/// The script failed: `fail`, a runtime error, a level not granted, `accept` failed.
pub const SCRIPT: u8 = 2;
/// Usage error: bad options, unknown or ambiguous command, directory argument, no glob match.
pub const USAGE: u8 = 3;
/// File error: cannot read or write, or a document changed on disk while the script ran.
pub const FILE: u8 = 4;
