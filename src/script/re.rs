//! The `re` module: Python's names and semantics over Rust `regex` syntax (api.md §7.1, D47).
//!
//! Offsets are character offsets, as Starlark strings are indexed by character. Patterns are
//! compiled once per process.

use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

use allocative::Allocative;
use regex::Regex;
use starlark::environment::{GlobalsBuilder, Methods, MethodsBuilder};
use starlark::eval::Evaluator;
use starlark::starlark_module;
use starlark::starlark_simple_value;
use starlark::values::dict::AllocDict;
use starlark::values::list::AllocList;
use starlark::values::none::NoneType;
use starlark::values::tuple::{AllocTuple, UnpackTuple};
use starlark::values::{Heap, NoSerialize, ProvidesStaticType, StarlarkValue, Value, starlark_value};

use super::objects::err;

thread_local! {
    static CACHE: RefCell<HashMap<String, Regex>> = RefCell::new(HashMap::new());
}

fn compile(pattern: &str) -> starlark::Result<Regex> {
    CACHE.with(|c| {
        if let Some(r) = c.borrow().get(pattern) {
            return Ok(r.clone());
        }
        let r = Regex::new(pattern).map_err(|e| err(format!("re: bad pattern {pattern:?}: {e}")))?;
        c.borrow_mut().insert(pattern.to_owned(), r.clone());
        Ok(r)
    })
}

/// Converts byte offsets to character offsets, fast for increasing offsets.
struct CharIndex<'a> {
    s: &'a str,
    byte: usize,
    chars: usize,
}

impl<'a> CharIndex<'a> {
    fn new(s: &'a str) -> Self {
        CharIndex { s, byte: 0, chars: 0 }
    }

    fn at(&mut self, b: usize) -> usize {
        if b < self.byte {
            self.byte = 0;
            self.chars = 0;
        }
        self.chars += self.s[self.byte..b].chars().count();
        self.byte = b;
        self.chars
    }
}

/// The byte offset of character `pos` (clamped to the end).
fn byte_of_char(s: &str, pos: i32) -> usize {
    if pos <= 0 {
        return 0;
    }
    s.char_indices().nth(pos as usize).map_or(s.len(), |(b, _)| b)
}

/// A match: Python's `re.Match`.
#[derive(Debug, ProvidesStaticType, NoSerialize, Allocative)]
pub struct MatchObj {
    #[allocative(skip)]
    string: Arc<str>,
    /// Byte spans per group.
    #[allocative(skip)]
    spans: Vec<Option<(usize, usize)>>,
    /// Character spans per group.
    #[allocative(skip)]
    char_spans: Vec<Option<(i32, i32)>>,
    #[allocative(skip)]
    names: Arc<Vec<Option<String>>>,
}

starlark_simple_value!(MatchObj);

impl fmt::Display for MatchObj {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (s, e) = self.char_spans[0].unwrap_or((0, 0));
        write!(f, "<re.Match span=({s}, {e}) match={:?}>", self.group_text(0).unwrap_or(""))
    }
}

#[starlark_value(type = "re.Match")]
impl<'v> StarlarkValue<'v> for MatchObj {
    fn get_methods() -> Option<&'static Methods> {
        Some(MATCH_METHODS.methods())
    }
}

impl MatchObj {
    fn new(string: &Arc<str>, caps: &regex::Captures, names: &Arc<Vec<Option<String>>>, idx: &mut CharIndex) -> Self {
        let spans: Vec<Option<(usize, usize)>> = (0..caps.len()).map(|i| caps.get(i).map(|m| (m.start(), m.end()))).collect();
        let char_spans = spans.iter().map(|s| s.map(|(a, b)| (idx.at(a) as i32, idx.at(b) as i32))).collect();
        MatchObj { string: string.clone(), spans, char_spans, names: names.clone() }
    }

    fn group_text(&self, i: usize) -> Option<&str> {
        self.spans.get(i).copied().flatten().map(|(a, b)| &self.string[a..b])
    }

    /// The group index named by an int or a str.
    fn index(&self, g: Value) -> starlark::Result<usize> {
        if let Some(n) = g.unpack_i32() {
            if n >= 0 && (n as usize) < self.spans.len() {
                return Ok(n as usize);
            }
            return Err(err(format!("no such group: {n}")));
        }
        if let Some(name) = g.unpack_str() {
            return self.names.iter().position(|x| x.as_deref() == Some(name)).ok_or_else(|| err(format!("no such group: {name:?}")));
        }
        Err(err(format!("group must be an int or a str, not {}", g.get_type())))
    }

    fn group_value<'v>(&self, i: usize, default: Value<'v>, heap: Heap<'v>) -> Value<'v> {
        match self.group_text(i) {
            Some(t) => heap.alloc(t),
            None => default,
        }
    }
}

starlark::methods_static!(MATCH_METHODS = match_methods);

#[starlark_module]
fn match_methods(builder: &mut MethodsBuilder) {
    /// The string the match was made in.
    #[starlark(attribute)]
    fn string(this: &MatchObj) -> starlark::Result<String> {
        Ok(this.string.to_string())
    }

    /// `m.group()`, `m.group(1)`, `m.group("name")`, `m.group(1, 2)`.
    fn group<'v>(this: &MatchObj, #[starlark(args)] groups: UnpackTuple<Value<'v>>, heap: Heap<'v>) -> starlark::Result<Value<'v>> {
        match groups.items.len() {
            0 => Ok(this.group_value(0, Value::new_none(), heap)),
            1 => Ok(this.group_value(this.index(groups.items[0])?, Value::new_none(), heap)),
            _ => {
                let mut out = Vec::new();
                for g in groups.items {
                    out.push(this.group_value(this.index(g)?, Value::new_none(), heap));
                }
                Ok(heap.alloc(AllocTuple(out)))
            }
        }
    }

    /// All groups after the whole match, as a tuple; `default` for groups that did not take part.
    fn groups<'v>(this: &MatchObj, #[starlark(default = NoneType)] default: Value<'v>, heap: Heap<'v>) -> starlark::Result<Value<'v>> {
        let items: Vec<Value> = (1..this.spans.len()).map(|i| this.group_value(i, default, heap)).collect();
        Ok(heap.alloc(AllocTuple(items)))
    }

    /// Named groups as a dict.
    fn groupdict<'v>(this: &MatchObj, #[starlark(default = NoneType)] default: Value<'v>, heap: Heap<'v>) -> starlark::Result<Value<'v>> {
        let items: Vec<(&str, Value)> = this
            .names
            .iter()
            .enumerate()
            .filter_map(|(i, n)| n.as_deref().map(|n| (n, this.group_value(i, default, heap))))
            .collect();
        Ok(heap.alloc(AllocDict(items)))
    }

    /// Character offset where the group starts; -1 if it did not take part.
    fn start<'v>(this: &MatchObj, #[starlark(default = 0)] group: Value<'v>) -> starlark::Result<i32> {
        Ok(this.char_spans[this.index(group)?].map_or(-1, |s| s.0))
    }

    fn end<'v>(this: &MatchObj, #[starlark(default = 0)] group: Value<'v>) -> starlark::Result<i32> {
        Ok(this.char_spans[this.index(group)?].map_or(-1, |s| s.1))
    }

    fn span<'v>(this: &MatchObj, #[starlark(default = 0)] group: Value<'v>, heap: Heap<'v>) -> starlark::Result<Value<'v>> {
        let (s, e) = this.char_spans[this.index(group)?].unwrap_or((-1, -1));
        Ok(heap.alloc((s, e)))
    }
}

fn names(re: &Regex) -> Arc<Vec<Option<String>>> {
    Arc::new(re.capture_names().map(|n| n.map(str::to_owned)).collect())
}

/// Expands a Python replacement template: `\1`, `\g<1>`, `\g<name>`, `\n`, `\t`, `\\`.
fn expand(template: &str, caps: &regex::Captures, re: &Regex) -> starlark::Result<String> {
    let mut out = String::new();
    let mut chars = template.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            None => return Err(err("re.sub: template ends with a backslash")),
            Some('\\') => out.push('\\'),
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('g') => {
                if chars.next() != Some('<') {
                    return Err(err("re.sub: expected \\g<group>"));
                }
                let name: String = chars.by_ref().take_while(|&c| c != '>').collect();
                let m = match name.parse::<usize>() {
                    Ok(n) if n < caps.len() => caps.get(n),
                    Ok(n) => return Err(err(format!("re.sub: no such group {n}"))),
                    Err(_) => {
                        if !re.capture_names().any(|x| x == Some(name.as_str())) {
                            return Err(err(format!("re.sub: no such group {name:?}")));
                        }
                        caps.name(&name)
                    }
                };
                out.push_str(m.map_or("", |m| m.as_str()));
            }
            Some(d) if d.is_ascii_digit() => {
                let mut num = d.to_string();
                if let Some(&d2) = chars.peek()
                    && d2.is_ascii_digit()
                {
                    num.push(d2);
                    chars.next();
                }
                let n: usize = num.parse().unwrap_or(0);
                if n >= caps.len() {
                    return Err(err(format!("re.sub: no such group {n}")));
                }
                out.push_str(caps.get(n).map_or("", |m| m.as_str()));
            }
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
        }
    }
    Ok(out)
}

#[starlark_module]
pub(crate) fn re_module(builder: &mut GlobalsBuilder) {
    /// The first match at or after character `pos`, or None.
    fn search<'v>(
        #[starlark(require = pos)] pattern: &str,
        #[starlark(require = pos)] s: &str,
        #[starlark(default = 0)] pos: i32,
        heap: Heap<'v>,
    ) -> starlark::Result<Value<'v>> {
        let re = compile(pattern)?;
        let string: Arc<str> = Arc::from(s);
        Ok(match re.captures_at(s, byte_of_char(s, pos)) {
            Some(c) => heap.alloc(MatchObj::new(&string, &c, &names(&re), &mut CharIndex::new(s))),
            None => Value::new_none(),
        })
    }

    /// A match starting exactly at character `pos`, or None.
    fn r#match<'v>(
        #[starlark(require = pos)] pattern: &str,
        #[starlark(require = pos)] s: &str,
        #[starlark(default = 0)] pos: i32,
        heap: Heap<'v>,
    ) -> starlark::Result<Value<'v>> {
        let re = compile(pattern)?;
        let start = byte_of_char(s, pos);
        let string: Arc<str> = Arc::from(s);
        // The leftmost match from `start` begins at `start` whenever any match does.
        Ok(match re.captures_at(s, start) {
            Some(c) if c.get(0).is_some_and(|m| m.start() == start) => {
                heap.alloc(MatchObj::new(&string, &c, &names(&re), &mut CharIndex::new(s)))
            }
            _ => Value::new_none(),
        })
    }

    /// A match of the whole string, or None.
    fn fullmatch<'v>(#[starlark(require = pos)] pattern: &str, #[starlark(require = pos)] s: &str, heap: Heap<'v>) -> starlark::Result<Value<'v>> {
        let re = compile(&format!(r"\A(?:{pattern})\z"))?;
        let original = compile(pattern)?;
        let string: Arc<str> = Arc::from(s);
        Ok(match re.captures(s) {
            Some(c) => heap.alloc(MatchObj::new(&string, &c, &names(&original), &mut CharIndex::new(s))),
            None => Value::new_none(),
        })
    }

    /// All non-overlapping matches, as a list.
    fn finditer<'v>(#[starlark(require = pos)] pattern: &str, #[starlark(require = pos)] s: &str, heap: Heap<'v>) -> starlark::Result<Value<'v>> {
        let re = compile(pattern)?;
        let string: Arc<str> = Arc::from(s);
        let n = names(&re);
        let mut idx = CharIndex::new(s);
        let items: Vec<Value> = re.captures_iter(s).map(|c| heap.alloc(MatchObj::new(&string, &c, &n, &mut idx))).collect();
        Ok(heap.alloc(AllocList(items)))
    }

    /// Strings (no groups), group strings (one group) or tuples of groups, as in Python.
    fn findall<'v>(#[starlark(require = pos)] pattern: &str, #[starlark(require = pos)] s: &str, heap: Heap<'v>) -> starlark::Result<Value<'v>> {
        let re = compile(pattern)?;
        let groups = re.captures_len() - 1;
        let text = |m: Option<regex::Match>| heap.alloc(m.map_or("", |m| m.as_str()));
        let items: Vec<Value> = re
            .captures_iter(s)
            .map(|c| match groups {
                0 => text(c.get(0)),
                1 => text(c.get(1)),
                _ => heap.alloc(AllocTuple((1..=groups).map(|i| text(c.get(i))).collect::<Vec<_>>())),
            })
            .collect();
        Ok(heap.alloc(AllocList(items)))
    }

    /// Replaces matches with `repl`: a template (`\1`, `\g<name>`) or a function of the match.
    fn sub<'v>(
        #[starlark(require = pos)] pattern: &str,
        #[starlark(require = pos)] repl: Value<'v>,
        #[starlark(require = pos)] s: &str,
        #[starlark(default = 0)] count: i32,
        eval: &mut Evaluator<'v, '_, '_>,
    ) -> starlark::Result<String> {
        let re = compile(pattern)?;
        let string: Arc<str> = Arc::from(s);
        let n = names(&re);
        let mut idx = CharIndex::new(s);
        let mut out = String::new();
        let mut last = 0;
        for (k, c) in re.captures_iter(s).enumerate() {
            if count > 0 && k as i32 >= count {
                break;
            }
            let m = c.get(0).expect("group 0");
            out.push_str(&s[last..m.start()]);
            if let Some(t) = repl.unpack_str() {
                out.push_str(&expand(t, &c, &re)?);
            } else {
                let mobj = eval.heap().alloc(MatchObj::new(&string, &c, &n, &mut idx));
                let r = eval.eval_function(repl, &[mobj], &[])?;
                let r = r.unpack_str().ok_or_else(|| err(format!("re.sub: the function must return a str, not {}", r.get_type())))?;
                out.push_str(r);
            }
            last = m.end();
        }
        out.push_str(&s[last..]);
        Ok(out)
    }

    /// Splits at matches; groups in the pattern are included, as in Python.
    fn split<'v>(
        #[starlark(require = pos)] pattern: &str,
        #[starlark(require = pos)] s: &str,
        #[starlark(default = 0)] maxsplit: i32,
        heap: Heap<'v>,
    ) -> starlark::Result<Value<'v>> {
        let re = compile(pattern)?;
        let mut items: Vec<Value> = Vec::new();
        let mut last = 0;
        for (k, c) in re.captures_iter(s).enumerate() {
            if maxsplit > 0 && k as i32 >= maxsplit {
                break;
            }
            let m = c.get(0).expect("group 0");
            items.push(heap.alloc(&s[last..m.start()]));
            for i in 1..c.len() {
                items.push(c.get(i).map_or(Value::new_none(), |g| heap.alloc(g.as_str())));
            }
            last = m.end();
        }
        items.push(heap.alloc(&s[last..]));
        Ok(heap.alloc(AllocList(items)))
    }

    /// `s` with regex metacharacters escaped.
    fn escape(#[starlark(require = pos)] s: &str) -> starlark::Result<String> {
        Ok(regex::escape(s))
    }
}
