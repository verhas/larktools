//! Host modules (api.md §7) and the globals scripts run with (api.md §8).

use std::collections::BTreeMap;

use sha2::Digest;
use starlark::environment::{Globals, GlobalsBuilder, LibraryExtension};
use starlark::starlark_module;
use starlark::values::bytes::StarlarkBytes;
use starlark::values::list::AllocList;
use starlark::values::tuple::UnpackTuple;
use starlark::values::{Heap, Value, ValueLike};
use unicode_normalization::UnicodeNormalization;
use unicode_width::UnicodeWidthStr;

use super::objects::err;
use super::re;
use crate::data;
use crate::time::Time;

/// The globals of commands and libraries: the standard library, the extras of D51 (including
/// Starlark's `json`, D49), and the host modules.
pub fn globals() -> Globals {
    GlobalsBuilder::extended_by(&[
        LibraryExtension::StructType,
        LibraryExtension::RecordType,
        LibraryExtension::EnumType,
        LibraryExtension::SetType,
        LibraryExtension::Map,
        LibraryExtension::Filter,
        LibraryExtension::Partial,
        LibraryExtension::Print,
        LibraryExtension::Pprint,
        LibraryExtension::Debug,
        LibraryExtension::Json,
        LibraryExtension::Typing,
    ])
    .with_namespace("re", re::re_module)
    .with_namespace("text", text_module)
    .with_namespace("path", path_module)
    .with_namespace("hash", hash_module)
    .with_namespace("toml", toml_module)
    .with_namespace("yaml", yaml_module)
    .with_namespace("xml", xml_module)
    .with_namespace("time", time_module)
    .build()
}

// ---------------------------------------------------------------------------------------------------
// text (D48, D53)
// ---------------------------------------------------------------------------------------------------

/// Display columns: East Asian wide and emoji 2, combining marks 0.
pub fn width(s: &str) -> usize {
    UnicodeWidthStr::width(s)
}

pub fn pad(s: &str, w: usize, align: &str) -> Result<String, String> {
    let gap = w.saturating_sub(width(s));
    Ok(match align {
        "left" => format!("{s}{}", " ".repeat(gap)),
        "right" => format!("{}{s}", " ".repeat(gap)),
        "center" => format!("{}{s}{}", " ".repeat(gap / 2), " ".repeat(gap - gap / 2)),
        other => return Err(format!("text.pad: align must be \"left\", \"right\" or \"center\", got {other:?}")),
    })
}

pub fn split_unescaped(s: &str, sep: &str, escape: &str) -> Result<Vec<String>, String> {
    if sep.is_empty() {
        return Err("text.split_unescaped: empty separator".into());
    }
    let esc = escape.chars().next();
    if escape.chars().count() > 1 {
        return Err("text.split_unescaped: escape must be one character or empty".into());
    }
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut rest = s;
    while !rest.is_empty() {
        let c = rest.chars().next().unwrap_or_default();
        if Some(c) == esc {
            current.push(c);
            rest = &rest[c.len_utf8()..];
            if let Some(next) = rest.chars().next() {
                current.push(next);
                rest = &rest[next.len_utf8()..];
            }
        } else if rest.starts_with(sep) {
            parts.push(std::mem::take(&mut current));
            rest = &rest[sep.len()..];
        } else {
            current.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    parts.push(current);
    Ok(parts)
}

#[starlark_module]
fn text_module(builder: &mut GlobalsBuilder) {
    /// Display columns of `s`.
    fn width(#[starlark(require = pos)] s: &str) -> starlark::Result<i32> {
        Ok(self::width(s) as i32)
    }

    /// `s` padded with spaces to `width` columns.
    fn pad(
        #[starlark(require = pos)] s: &str,
        #[starlark(require = pos)] width: i32,
        #[starlark(default = "left")] align: &str,
    ) -> starlark::Result<String> {
        self::pad(s, width.max(0) as usize, align).map_err(err)
    }

    /// Unicode normalisation: NFC, NFD, NFKC, NFKD.
    fn normalize(#[starlark(require = pos)] s: &str, #[starlark(default = "NFC")] form: &str) -> starlark::Result<String> {
        Ok(match form {
            "NFC" => s.nfc().collect(),
            "NFD" => s.nfd().collect(),
            "NFKC" => s.nfkc().collect(),
            "NFKD" => s.nfkd().collect(),
            other => return Err(err(format!("text.normalize: form must be NFC, NFD, NFKC or NFKD, got {other:?}"))),
        })
    }

    /// How many characters at the start of `s` are in `chars`.
    fn leading(#[starlark(require = pos)] s: &str, #[starlark(default = " ")] chars: &str) -> starlark::Result<i32> {
        Ok(s.chars().take_while(|c| chars.contains(*c)).count() as i32)
    }

    /// Split at `sep` where it is not preceded by `escape`; escapes are kept.
    fn split_unescaped<'v>(
        #[starlark(require = pos)] s: &str,
        #[starlark(require = pos)] sep: &str,
        #[starlark(default = "\\")] escape: &str,
        heap: Heap<'v>,
    ) -> starlark::Result<Value<'v>> {
        Ok(heap.alloc(AllocList(self::split_unescaped(s, sep, escape).map_err(err)?)))
    }
}

// ---------------------------------------------------------------------------------------------------
// path (api.md §7.4): lexical, `/`-separated
// ---------------------------------------------------------------------------------------------------

/// Lexical normalisation: `.` and `a/..` removed; leading `..` kept; `//` and `/` prefixes kept.
pub fn normalize_path(p: &str) -> String {
    let p = p.replace('\\', "/");
    let (prefix, rest) = if let Some(r) = p.strip_prefix("//") {
        ("//", r)
    } else if let Some(r) = p.strip_prefix('/') {
        ("/", r)
    } else {
        ("", p.as_str())
    };
    let mut parts: Vec<&str> = Vec::new();
    for part in rest.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if parts.last().is_some_and(|l| *l != "..") {
                    parts.pop();
                } else if prefix.is_empty() {
                    parts.push("..");
                }
            }
            x => parts.push(x),
        }
    }
    let joined = parts.join("/");
    if joined.is_empty() {
        if prefix.is_empty() { ".".to_owned() } else { prefix.to_owned() }
    } else {
        format!("{prefix}{joined}")
    }
}

fn path_join(parts: &[&str]) -> String {
    let mut out = String::new();
    for p in parts {
        if p.starts_with('/') || out.is_empty() {
            out = (*p).to_owned();
        } else if out.ends_with('/') {
            out.push_str(p);
        } else {
            out.push('/');
            out.push_str(p);
        }
    }
    out
}

fn basename(p: &str) -> &str {
    p.rsplit('/').next().unwrap_or(p)
}

fn split_ext(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(i) if i > 0 && !name[..i].chars().all(|c| c == '.') => (&name[..i], &name[i..]),
        _ => (name, ""),
    }
}

/// `target` relative to the directory `start`; both relative, or both `//`.
pub fn relative_path(target: &str, start: &str) -> Result<String, String> {
    let t = normalize_path(target);
    let s = normalize_path(start);
    if t.starts_with("//") != s.starts_with("//") || t.starts_with('/') != s.starts_with('/') {
        return Err(format!("path.relative({target:?}, {start:?}): both paths must be relative, or both start with //"));
    }
    let comps = |p: &str| -> Vec<String> {
        p.trim_start_matches('/').split('/').filter(|c| !c.is_empty() && *c != ".").map(str::to_owned).collect()
    };
    let (tc, sc) = (comps(&t), comps(&s));
    if sc.iter().any(|c| c == "..") && !tc.starts_with(&sc) {
        return Err(format!("path.relative({target:?}, {start:?}): start must not go above its base"));
    }
    let common = tc.iter().zip(&sc).take_while(|(a, b)| a == b).count();
    let mut out: Vec<String> = vec!["..".to_owned(); sc.len() - common];
    out.extend(tc[common..].iter().cloned());
    Ok(if out.is_empty() { ".".to_owned() } else { out.join("/") })
}

#[starlark_module]
fn path_module(builder: &mut GlobalsBuilder) {
    fn join(#[starlark(args)] parts: UnpackTuple<&str>) -> starlark::Result<String> {
        Ok(path_join(&parts.items))
    }

    fn dirname(#[starlark(require = pos)] p: &str) -> starlark::Result<String> {
        Ok(match p.rfind('/') {
            Some(0) => "/".to_owned(),
            Some(1) if p.starts_with("//") => "//".to_owned(),
            Some(i) => p[..i].to_owned(),
            None => String::new(),
        })
    }

    fn basename(#[starlark(require = pos)] p: &str) -> starlark::Result<String> {
        Ok(self::basename(p).to_owned())
    }

    /// The last segment without its extension.
    fn stem(#[starlark(require = pos)] p: &str) -> starlark::Result<String> {
        Ok(split_ext(self::basename(p)).0.to_owned())
    }

    /// The extension with its dot (`.md`), or "".
    fn ext(#[starlark(require = pos)] p: &str) -> starlark::Result<String> {
        Ok(split_ext(self::basename(p)).1.to_owned())
    }

    fn normalize(#[starlark(require = pos)] p: &str) -> starlark::Result<String> {
        Ok(normalize_path(p))
    }

    /// `target` relative to the directory `start`.
    fn relative(#[starlark(require = pos)] target: &str, #[starlark(require = pos)] start: &str) -> starlark::Result<String> {
        relative_path(target, start).map_err(err)
    }

    fn is_root_relative(#[starlark(require = pos)] p: &str) -> starlark::Result<bool> {
        Ok(p.starts_with("//"))
    }
}

// ---------------------------------------------------------------------------------------------------
// hash (D50), data formats (D49, D65), time (D60)
// ---------------------------------------------------------------------------------------------------

fn hash_input<'v>(v: Value<'v>) -> starlark::Result<&'v [u8]> {
    if let Some(s) = v.unpack_str() {
        Ok(s.as_bytes())
    } else if let Some(b) = v.downcast_ref::<StarlarkBytes>() {
        Ok(b.as_bytes())
    } else {
        Err(err(format!("hash: expected str or bytes, got {}", v.get_type())))
    }
}

#[starlark_module]
fn hash_module(builder: &mut GlobalsBuilder) {
    fn sha256<'v>(#[starlark(require = pos)] v: Value<'v>) -> starlark::Result<String> {
        let digest = sha2::Sha256::digest(hash_input(v)?);
        Ok(digest.iter().map(|b| format!("{b:02x}")).collect())
    }

    fn blake3<'v>(#[starlark(require = pos)] v: Value<'v>) -> starlark::Result<String> {
        Ok(::blake3::hash(hash_input(v)?).to_hex().to_string())
    }
}

#[starlark_module]
fn toml_module(builder: &mut GlobalsBuilder) {
    /// Parsed TOML text; dates and times become strings.
    fn decode<'v>(#[starlark(require = pos)] s: &str, heap: Heap<'v>) -> starlark::Result<Value<'v>> {
        let v: toml::Value = toml::from_str(s).map_err(|e| err(format!("toml.decode: {e}")))?;
        Ok(heap.alloc(data::toml_to_json(v)))
    }
}

#[starlark_module]
fn yaml_module(builder: &mut GlobalsBuilder) {
    /// Parsed YAML text; the first document; empty text is None.
    fn decode<'v>(#[starlark(require = pos)] s: &str, heap: Heap<'v>) -> starlark::Result<Value<'v>> {
        Ok(heap.alloc(data::parse_yaml(s).map_err(|e| err(format!("yaml.decode: {e}")))?))
    }
}

#[starlark_module]
fn xml_module(builder: &mut GlobalsBuilder) {
    /// Parsed XML text with marklark's conventions (D65).
    fn decode<'v>(
        #[starlark(require = pos)] s: &str,
        #[starlark(default = NoneType)] xmlns: Value<'v>,
        heap: Heap<'v>,
    ) -> starlark::Result<Value<'v>> {
        let mut map = BTreeMap::new();
        if !xmlns.is_none() {
            let json = xmlns.to_json_value().map_err(|e| err(format!("xml.decode: xmlns: {e}")))?;
            let obj = json.as_object().ok_or_else(|| err("xml.decode: xmlns must be a dict {name: url}"))?;
            for (k, v) in obj {
                let url = v.as_str().ok_or_else(|| err("xml.decode: xmlns values must be strings"))?;
                map.insert(k.clone(), url.to_owned());
            }
        }
        Ok(heap.alloc(data::parse_xml(s, &map).map_err(|e| err(format!("xml.decode: {e}")))?))
    }
}

use starlark::values::none::NoneType;

#[starlark_module]
fn time_module(builder: &mut GlobalsBuilder) {
    /// A time value from RFC 3339 text.
    fn parse(#[starlark(require = pos)] s: &str) -> starlark::Result<Time> {
        Time::parse(s).map_err(err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_helpers() {
        assert_eq!(width("日本"), 4);
        assert_eq!(width("e\u{301}"), 1);
        assert_eq!(pad("ab", 5, "center").unwrap(), " ab  ");
        assert_eq!(pad("abcdef", 3, "left").unwrap(), "abcdef");
        assert_eq!(split_unescaped(r"a|b\|c|d", "|", "\\").unwrap(), ["a", r"b\|c", "d"]);
        assert_eq!(split_unescaped("a||", "|", "").unwrap(), ["a", "", ""]);
    }

    #[test]
    fn paths() {
        assert_eq!(normalize_path("a/./b/../c"), "a/c");
        assert_eq!(normalize_path("../a/../../b"), "../../b");
        assert_eq!(normalize_path("//a/../.."), "//");
        assert_eq!(path_join(&["a", "b", "/c", "d"]), "/c/d");
        assert_eq!(split_ext(".bashrc"), (".bashrc", ""));
        assert_eq!(split_ext("a.tar.gz"), ("a.tar", ".gz"));
        assert_eq!(relative_path("docs/img/a.png", "docs/guide").unwrap(), "../img/a.png");
        assert_eq!(relative_path("//a/b", "//a").unwrap(), "b");
        assert_eq!(relative_path("a", "a").unwrap(), ".");
        assert!(relative_path("//a", "b").is_err());
    }
}
