//! The Starlark language settings for scripts.
//!
//! The dialect is pinned here, in one place, and matches marklark's (spec §5.1): the extended dialect,
//! which has no `while`.

use starlark::syntax::{AstModule, Dialect};

/// The dialect commands and libraries are parsed and run with.
pub fn dialect() -> Dialect {
    Dialect::Extended
}

/// A script that does not parse.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    pub message: String,
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ParseError {}

/// Parses a script. `name` appears in error messages.
pub fn parse(name: &str, source: &str) -> Result<AstModule, ParseError> {
    AstModule::parse(name, source.to_owned(), &dialect()).map_err(|e| ParseError { message: e.to_string() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_while_but_load() {
        assert!(parse("t", "while True:\n    pass\n").is_err());
        assert!(parse("t", "load('x.star', 'y')\n").is_ok());
    }

    /// The acceptance scripts in `examples/` parse with the pinned dialect.
    #[test]
    fn examples_parse() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/.larktools");
        let mut count = 0;
        for dir in ["commands", "lib"] {
            for entry in std::fs::read_dir(root.join(dir)).unwrap() {
                let path = entry.unwrap().path();
                if path.extension().is_some_and(|e| e == "star") {
                    let source = std::fs::read_to_string(&path).unwrap();
                    parse(&path.display().to_string(), &source).unwrap();
                    count += 1;
                }
            }
        }
        assert_eq!(count, 4);
    }
}
