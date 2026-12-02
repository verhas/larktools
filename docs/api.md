# Script API

The functions and objects a command script can use. Items with a `D` number are decided
([decisions.md](decisions.md)); items marked **[proposed]** are details filled in by the author, open
for review. Spec §5 summarises this file.

## 1. Principles

1. **Deterministic except the clock** (D54). Same documents, same readable files, same options and the
   same clock reading → same result. One clock reading per run (`ctx.now()`); no randomness,
   environment, network or processes.
2. **Small host, rich libraries.** The host provides what Starlark cannot do well or safely: file access
   under the levels, regular expressions, Unicode, data formats, hashing, and helpers for loops that
   are slow in Starlark (D53). Format knowledge is in `.star` libraries (D10).
3. **Familiar to agents.** Where Python has an equivalent, names and behaviour follow Python (D47).
4. **Explicit and loud.** Every document is finished explicitly as proposed, checked or failed (D44,
   D56); a wrong call stops the script with a message naming the call; by default nothing is written
   unless every document succeeded (D57).

## 2. Entry point (D8)

```python
def main(ctx, docs):
    ...
```

`docs` is the list of documents in argument order. The return value is ignored.

## 3. Files and documents

A **file** is a read-only view of a file in the project. A **document** is a file named on the command
line; only documents can be changed (D13).

### 3.1 Members of every file

| Member | Meaning |
|---|---|
| `f.path` | the path as written by the user or the script: `docs/a.md`, `../pom.xml`, `//pom.xml`, `-` |
| `f.root_path` | normalised and root-relative: `//docs/a.md` (`None` for stdin) |
| `f.name` | the last path segment: `a.md` |
| `f.text` | the content as `str`, normalised (§3.3); fails if not UTF-8 (D35) |
| `f.lines` | `f.text.split("\n")`: a new list on every access, so the script may change it |
| `f.bytes` | the raw content as `bytes` |
| `f.is_text` | whether `f.text` works |
| `f.newline` | `"\n"`, `"\r\n"`, or `None` for mixed endings (D43) |
| `f.bom` | whether the file starts with a UTF-8 BOM |
| `f.file(path)` | level 2: the file at `path`, relative to this file's directory, `//` for the root (D34, D41); fails if missing (D42) |
| `f.exists(path)` | level 2: whether it exists; secrets and gitignored files never do (D5) |
| `f.glob(pattern)` | level 3: the matching files, sorted (D40) |
| `f.warn(message, line=None)` | a warning about this file (§6, D55) |
| `f.error(message, line=None)` | an error about this file; for a document, it will end as failed (D56) |

Content is read lazily and once per run.

### 3.2 Documents (D44, D55, D56)

A document also has `doc.index`, its position in `docs`, and three methods that **finish** it. Each
document is finished exactly once:

| Call | Outcome |
|---|---|
| `doc.propose(content)` | **proposed**: the command's new content (`str` or `bytes`); equal to the old content means no change |
| `doc.checked()` | **checked**: the command looked at it; nothing to change, and it is fine |
| `doc.failed(message)` | **failed**: no new content, and it is not fine, because `message` |

A document on which `doc.error(...)` was called ends as failed whichever way it is finished;
`doc.failed(message)` is one more error plus finishing. After finishing, every use of the document is
an error: its content, its relative reads, its messages, a second finishing call. A document that is
not finished when `main` returns is an error.

Only documents have these methods; a file read with `f.file(...)` cannot be changed (D13).

What a failure means for writing is in §6.1.

### 3.3 Line endings and BOM (D43)

`text` and `lines` have the BOM removed and `\r\n` turned into `\n`. A `str` proposal is written with the
document's convention restored: CRLF if it used CRLF throughout, and the BOM if it had one. A file with
mixed endings is not normalised (`\r` stays visible). `bytes` is never normalised; a `bytes` proposal is
written as is.

## 4. The context `ctx`

| Member | Meaning |
|---|---|
| `ctx.option(name, default)` | a script option, converted to the type of `default` (§5, D45) |
| `ctx.options` | all options as given: `{name: str or True}` |
| `ctx.level` | the granted level, 1–3 (D4) |
| `ctx.require(n)` | fail with "`<command>` needs -a`n`" unless `ctx.level >= n` (D12) |
| `ctx.accept("UTF-8")` | fail unless every document is valid UTF-8 (D35) |
| `ctx.warn(message)` | a warning about no particular file (§6) |
| `ctx.error(message)` | an error about no particular file; the script continues; nothing is written, exit 2 (D46, D57) |
| `ctx.file(path)`, `ctx.exists(path)`, `ctx.glob(pattern)` | as on files (§3.1), `//` paths only (D41) |
| `ctx.now()` | the run's single clock reading, a time value (§4.1, D54) |
| `ctx.command` | the name the command was invoked by: `number`, `markdown::ft` (D52) |
| `ctx.api` | the script API version, an int; `1` in the first release (D52) |
| `ctx.require_api(n)` | fail with "needs larktools with script API `n`" unless `ctx.api >= n` (D52) |

### 4.1 Time (D54)

`ctx.now()` returns the instant the run started; every call in a run returns the same one. Unless
fixed by `--now=<RFC 3339 time>` or `SOURCE_DATE_EPOCH` (seconds), it is the system clock.

| Member | Meaning |
|---|---|
| `t.epoch` | seconds since 1970-01-01 UTC (int) |
| `t.utc`, `t.local` | broken-down time: `year`, `month`, `day`, `hour`, `minute`, `second`, `weekday` (0 = Monday), `offset` (`"+01:00"`, `"+00:00"` for UTC), `zone` (IANA name such as `"Europe/Budapest"` when known, `"UTC"`) |
| `t.format(fmt, tz="local")` | `strftime`-style formatting (`%Y-%m-%d %H:%M:%S %z`, `%Z`, …); `tz` is `"local"` or `"utc"` |
| `t.iso(tz="local")` | RFC 3339: `2026-12-02T13:42:05+01:00`, or `…Z` for UTC |

[proposed] The local time zone is the system's; the `TZ` environment variable overrides it (tests set
`TZ=UTC` together with `--now`). Precision is whole seconds.

**Changing a timestamp only when the content changed** (the pattern of D54), with the example library
`stamp.star`:

```python
load("stamp.star", "finish_stamped")

def main(ctx, docs):
    ctx.require(2)
    ctx.accept("UTF-8")
    stamp = "Information was fetched " + ctx.now().format("%Y-%m-%d %H:%M %Z")
    for doc in docs:
        new = include_prices(doc.text, doc.file("//data/prices.md").text)  # the script's own work
        finish_stamped(doc, new, r"(?m)^Information was fetched .*$", stamp)
```

`finish_stamped` calls `doc.checked()` if `new` equals the document's text (the old timestamp is
still in `new`, so a moved clock alone is no change); otherwise it replaces the stamp line and calls
`doc.propose`.

## 5. Options (D18, D45)

`ctx.option(name, default)` converts by the type of `default`:

| `default` | `--name` | `--name=value` | absent |
|---|---|---|---|
| `bool` | `True` | `true` / `false`, else error | `default` |
| `int` | error | parsed, else error "`--name`: not a number" | `default` |
| `str` | error | `value` | `default` |
| `list` [proposed] | error | `value` split at `,` | `default` |
| `None` [proposed] | `True` | `value` as `str` | `None` |

An option given on the command line that the script never asked for with `ctx.option` is an error
when `main` returns ("unknown option `--widht`"); nothing is written. [proposed] Reading `ctx.options`
marks every option as asked for: a script that does so checks names itself.

## 6. Messages and failures (D36, D46, D55–D57)

- `print(...)` writes to stderr.
- `f.warn` / `f.error` print `path:line: warning: message` / `path:line: error: message`, the compiler
  format editors link to; `line` is 1-based and optional. `ctx.warn` / `ctx.error` print without a
  location.
- `fail(message)` stops the script at once; larktools adds the script's file and line.

### 6.1 What gets written (D57)

| What happened | Default | `--partial` | Exit |
|---|---|---|---|
| every document proposed or checked, no `ctx.error` | proposals written | same | 0 |
| some documents failed, or `ctx.error` was called | nothing written | proposals of the documents that did not fail written; failed ones untouched | 2 |
| the script stopped: `fail()`, runtime error, level not granted, unknown option, unfinished document | nothing written | nothing written | 2 |

The script always runs to the end of `main` unless it stops, so one run reports every failed document.
[proposed] `ctx.error` blocks writing even with `--partial`, as it belongs to no document.

## 7. Host modules

### 7.1 `re` (D47)

Rust `regex` syntax (no back-references or look-around; linear time). Python names and semantics:

| Function | Notes |
|---|---|
| `re.search(pattern, s, pos=0)` | match or `None` |
| `re.match(pattern, s, pos=0)` | anchored at `pos` |
| `re.fullmatch(pattern, s)` | |
| `re.finditer(pattern, s)` | a list of matches (not an iterator) |
| `re.findall(pattern, s)` | strings, or tuples of groups, as in Python |
| `re.sub(pattern, repl, s, count=0)` | `repl` is a string (`\1`, `\g<name>`) or a function `match → str` |
| `re.split(pattern, s, maxsplit=0)` | |
| `re.escape(s)` | |

Flags are inline: `(?i)`, `(?m)`, `(?s)`, `(?x)`. A match `m` has `m.group(n=0)` (also by name),
`m.groups()`, `m.groupdict()`, `m.start(n=0)`, `m.end(n=0)`, `m.span(n=0)`, `m.string`. Offsets are
character offsets, matching Starlark string indexing (`len("ä") == 1`). Patterns are compiled once
per run.

### 7.2 `text` (D48, D53)

| Function | Meaning |
|---|---|
| `text.width(s)` | display columns: East Asian wide and emoji 2, combining marks 0 |
| `text.pad(s, width, align="left")` | pad with spaces to `width` columns; `"left"`, `"right"`, `"center"` |
| `text.normalize(s, form="NFC")` | Unicode normalisation: `NFC`, `NFD`, `NFKC`, `NFKD` |
| `text.leading(s, chars=" ")` [proposed] | how many characters at the start of `s` are in `chars` (indentation, `#` runs, fence runs) |
| `text.split_unescaped(s, sep, escape="\\")` [proposed] | split at `sep` not preceded by `escape`; escapes are kept (table rows) |

[proposed] More hot-loop helpers are added when a library needs them; each must be format-neutral.

### 7.3 Data formats (D49)

`json.encode(v)`, `json.decode(s)`; `toml.decode(s)`; `yaml.decode(s)`.

### 7.4 `path`

`path.join(a, b, …)`, `path.dirname(p)`, `path.basename(p)`, `path.stem(p)`, `path.ext(p)`,
`path.normalize(p)`, `path.relative(target, start)` (rewriting links between documents),
`path.is_root_relative(p)`. Lexical, `/`-separated, no file access.

### 7.5 `hash` (D50)

`hash.sha256(v)`, `hash.blake3(v)`: `v` is `str` (as UTF-8) or `bytes`; the result is lower-case hex.

## 8. Starlark (D51)

The extended dialect pinned in `src/lang.rs`, as in marklark: no `while`, top-level `for` allowed. On top
of the standard library: type annotations (allowed, not required, checked at run time), `struct`,
`record`, `enum`, `set`, `map`, `filter`, `partial`, `print` (stderr). [proposed] Also `pprint` and
`debug` (stderr). Not available: `breakpoint`, `call_stack`, internals. `load()`: D14, spec §4.4.

## 9. Deliberately absent

- Writing anything but documents (D13; writing another file with the user's consent comes later).
- Running another command; `load()` shares code.
- State kept between runs, environment variables, randomness. (The clock is one reading per run, D54.)
- Format knowledge in the host (D10).
- Asking the user anything.

## 10. Example

```python
"""Report broken relative links in Markdown documents.

Options:
  --fix-case   fix links that differ from an existing file only in letter case (not implemented)
"""

def main(ctx, docs: list) -> None:            # annotations are optional
    ctx.require(2)                             # reads the link targets
    ctx.accept("UTF-8")
    ctx.option("fix-case", False)              # asked for, so not "unknown"
    for doc in docs:
        for n, line in enumerate(doc.lines):
            for m in re.finditer(r"\]\(([^)#\s]+)(#[^)]*)?\)", line):
                target = m.group(1)
                if "://" in target or target.startswith("mailto:"):
                    continue
                if not doc.exists(target):
                    doc.error("broken link: " + target, n + 1)
        doc.checked()                          # failed instead if doc.error was called
```
