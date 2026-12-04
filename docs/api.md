# Script API

The functions and objects a command script can use. Everything here is decided; the `D` numbers point
to the reasoning in [decisions.md](decisions.md). Spec §5 summarises this file.

## 1. Principles

1. **Deterministic except the clock** (D54). Same documents, same readable files, same options and the
   same time → same result. The time is one value per run, `ctx.now` (D60); no randomness,
   environment, network or processes. `--check` relies on this: it reruns at the stored time (D63).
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

A command may also define, or load from a library, the function that reads a document's stored
generation time (D62):

```python
def time_generated(ctx, doc):
    ...                       # a time value, or None
```

If it exists, larktools calls it for every document before `main`; the result is `doc.time`. It may
read the document and, at the granted level, other files; it must not finish the document. A library
offers it for its format, and a command takes it with one line:
`load("markdown.star", "time_generated")`. There is no wildcard load.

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

A document also has `doc.index`, its position in `docs`; `doc.time`, when its content was last
generated, as `time_generated` returned it, or `None` (§2, D62); and three methods that **finish** it. Each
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
| `ctx.option(name, type=str)` | a mandatory script option (§5, D58) |
| `ctx.options` | all options as given: `{name: str or True}` |
| `ctx.level` | the granted level, 1–3 (D4) |
| `ctx.require(level=n, api=n)` | named arguments only; fail with "`<command>` needs -a`n`" unless `ctx.level >= level`, with "`<command>` needs larktools with script API `n`" unless `ctx.api >= api` (D59) |
| `ctx.accept("UTF-8")` | fail unless every document is valid UTF-8 (D35) |
| `ctx.output(text)` | writes `text` and a newline to the command's output: stdout, or `output` in the MCP result (§6, D78); needs `ctx.require(api=2)` |
| `ctx.warn(message)` | a warning about no particular file (§6) |
| `ctx.error(message)` | an error about no particular file; the script continues; nothing is written, exit 2 (D46, D57) |
| `ctx.file(path)`, `ctx.exists(path)`, `ctx.glob(pattern)` | as on files (§3.1), `//` paths only (D41) |
| `ctx.now` | the run's time, a time value (§4.1, D60) |
| `ctx.command` | the name the command was invoked by: `number`, `markdown::ft` (D52) |
| `ctx.api` | the script API version, an int; `1` in the first release, `2` with `ctx.output` (D52, D78) |

### 4.1 Time (D54, D60, D62, D63)

`ctx.now` is the run's time: the system clock when the run started, or the time given by `--now` or
`SOURCE_DATE_EPOCH` (seconds). It has the same value throughout the run. Under `--check` it is the
document's stored time instead (below).

| Member | Meaning |
|---|---|
| `t.epoch` | seconds since 1970-01-01 UTC (int) |
| `t.filetime` | 100 ns steps since 1601-01-01 UTC, the Windows `FILETIME` (int) |
| `t.utc`, `t.local` | broken-down time: `year`, `month`, `day`, `hour`, `minute`, `second`, `nanosecond`, `weekday` (0 = Monday), `offset` (`"+01:00"`, `"+00:00"` for UTC), `zone` (IANA name such as `"Europe/Budapest"` when known, `"UTC"`) |
| `t.format(fmt, tz="local")` | `strftime`-style formatting (`%Y-%m-%d %H:%M:%S %z`, `%Z`, …); `tz` is `"local"` or `"utc"` |
| `t.iso(tz="local", digits=0)` | RFC 3339: `2026-12-02T13:42:05+01:00`, or `…Z` for UTC; `digits` fractional-second digits |
| `time.parse(s)` | a time value from RFC 3339 text; fails on anything else (D60) |

The local time zone is the system's; the `TZ` environment variable overrides it (tests set
`TZ=UTC` together with `--now`).

**Stored times and `--check`** (D62, D63). A document that shows when its content was generated
stores that time itself, and `time_generated` reads it back as `doc.time`:

| Mode | `ctx.now` | Result |
|---|---|---|
| apply, `--diff` | the run's time | the script decides whether to change the stored time, usually only when the content around it changed |
| `--check` | the document's `doc.time`; the run's time if it is `None` | the whole proposal is compared with the document; equal means up to date |

Under `--check` the run is a replay: unchanged inputs reproduce the document exactly, stored time
included, whatever the script did with the time. A document with no stored time is checked against
the current time, so if the script writes one, the document shows as out of date. `--now TIME`
replaces the clock only, never a stored time.

**Several stored times** (D63). `ctx.now` has one value per run, so `main` runs once per distinct
stored time, plus once at the current time if a document has none. Every run gets all documents in
`docs`, because a command may carry state from one document to the next (`number` does); each
document is **judged** only in the run with its own time. For
`larktools --check prices intro.md setup.md pricing.md faq.md`, where `intro.md` and `setup.md` were
generated at T1, `pricing.md` at T3, and `faq.md` has no stored time:

| Run | `ctx.now` | `docs` | Judged |
|---|---|---|---|
| 1 | T1 | intro, setup, pricing, faq | `intro.md`, `setup.md` |
| 2 | T3 | intro, setup, pricing, faq | `pricing.md` |
| 3 | the run's time (clock, `--now`, `SOURCE_DATE_EPOCH`) | intro, setup, pricing, faq | `faq.md` |

- Every run must finish every document; an unfinished document or a script that stops is an error in
  any run (exit 2).
- In a run, the outcome and the messages of a document not judged there are ignored: at T1,
  `pricing.md` may well look out of date, but that is not its time.
- Messages about no document (`ctx.warn`, `ctx.error`) count from every run; identical ones are
  printed once.
- The exit code is taken over the judged results: 1 if a judged proposal differs from its document,
  2 if a judged document failed or `ctx.error` was called, otherwise 0. The runs share no state, so
  their order does not matter.

**One run is enough when the time is not read.** If the first run never reads `ctx.now`, the other
runs would take exactly the same steps (nothing else varies, D54), so all documents are judged from
the first run and no more runs are made. Any read during `main` counts, also inside a library
function and even if the value is thrown away. Reads inside `time_generated` do not: it runs once per
document before the runs, and its result `doc.time` is an input, the same in every run. A command that
shows no time, like `number` or `align-tables`, therefore always checks in one run.

Example, with the front-matter helpers of `markdown.star` (D64):

```python
load("markdown.star", "time_generated", "set_front_matter")

def main(ctx, docs):
    ctx.require(level=2)
    ctx.accept("UTF-8")
    for doc in docs:
        new = include_prices(doc.text, doc.file("//data/prices.md").text)  # the script's own work
        if new == doc.text:
            doc.checked()                    # only the clock moved: keep the stored time
        else:
            doc.propose(set_front_matter(new, "generated", ctx.now.iso()))
```

`new` keeps the old front matter, so it equals the document when no price changed. Under `--check`
the replay at the stored time gives the same text, and a changed price gives a different one.

## 5. Options (D18, D45)

`ctx.option(name, default)` converts by the type of `default`:

| `default` | `--name` | `--name=value` | absent |
|---|---|---|---|
| `bool` | `True` | `true` / `false`, else error | `default` |
| `int` | error | parsed, else error "`--name`: not a number" | `default` |
| `str` | error | `value` | `default` |
| `list` | error | `value` split at `,` | `default` |
| `None` | `True` | `value` as `str` | `None` |

`ctx.option(name)` without a default makes the option mandatory (D58): if it is missing, the script
stops with "`--name` is required". The value is a `str`; `ctx.option(name, type=int)` (also `bool`,
`list`) converts it as the table does. Only `type=bool` accepts a bare `--name`.

An option given on the command line that the script never asked for with `ctx.option` is an error
when `main` returns, such as `--widht` for `--width`; nothing is written. Reading `ctx.options`
marks every option as asked for: a script that does so checks names itself.

"Unknown" means "not read by this run", not only "misspelled". A valid option can go unread because
another option makes it pointless. If `number` read `--start` only when not removing numbers,
`larktools number --remove --start=3 docs/*.md` would stop with an unknown-option error, although
`--start` is one of its options. The message therefore says what larktools knows:
"`--start` was not used by `number` (misspelled, or not valid with the other options given)". A
script gives a clearer message by reading every option at the start and rejecting the combination
itself:

```python
remove = ctx.option("remove", False)
start = ctx.option("start", None)          # None: not given
if remove and start != None:
    fail("--start cannot be used with --remove")
start = int(start) if start != None else 1
```

## 6. Messages and failures (D36, D46, D55–D57)

- `print(...)` writes to stderr.
- `ctx.output(text)` is the command's answer, for commands that report rather than change (D78):
  stdout after the run, or the MCP result's `output`. Shown when `main` runs to its end,
  also if documents failed; not when the script stops, and not under `--check`. With `-` it takes the
  place of the unchanged document on stdout; changing the document as well is an error.
- `f.warn` / `f.error` print `path:line: warning: message` / `path:line: error: message`, the compiler
  format editors link to; `line` is 1-based and optional. `ctx.warn` / `ctx.error` print without a
  location.
- `fail(message)` stops the script at once; the user sees the message, prefixed with the command's name
  and followed by the script's file and line, without a traceback (D77). Write it for the user:
  name the option and its value, say what is valid, give an example.

### 6.1 What gets written (D57)

| What happened | Default | `--partial` | Exit |
|---|---|---|---|
| every document proposed or checked, no `ctx.error` | proposals written | same | 0 |
| some documents failed, or `ctx.error` was called | nothing written | proposals of the documents that did not fail written; failed ones untouched | 2 |
| the script stopped: `fail()`, runtime error, level not granted, unknown option, unfinished document | nothing written | nothing written | 2 |

The script always runs to the end of `main` unless it stops, so one run reports every failed document.
`ctx.error` blocks writing even with `--partial`, as it belongs to no document.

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
| `text.leading(s, chars=" ")` | how many characters at the start of `s` are in `chars` (indentation, `#` runs, fence runs) |
| `text.split_unescaped(s, sep, escape="\\")` | split at `sep` not preceded by `escape`; escapes are kept (table rows) |

More hot-loop helpers are added when a library needs them; each must be format-neutral.

### 7.3 Data formats (D49, D65)

`json.encode(v)`, `json.decode(s)`; `toml.decode(s)`; `yaml.decode(s)`; `xml.decode(s, xmlns=None)`.
They take text, not paths: `toml.decode(doc.file("//Cargo.toml").text)`. TOML dates and times become
strings.

`xml.decode` follows marklark's `xml()` (and mdship IMPORT):

- the result is wrapped in the root element's name: `xml.decode(pom)["project"]["version"]`;
- attributes become keys `@name`;
- an element with only text is that text; an element with text and attributes or children keeps the
  text under `_text`; an empty element is an empty dict;
- repeated child elements become a list (a single one is not a list);
- namespaces are stripped. `xmlns` maps names to namespace URLs that are kept; their elements and
  attributes become `name_local`: `xml.decode(pom, xmlns={"m": "http://maven.apache.org/POM/4.0.0"})`;
- two names that would become the same key (`<a:id>` and `<b:id>`) are an error: map one of the
  namespaces with `xmlns`;
- XML with a DTD is refused.

### 7.4 `path`

`path.join(a, b, …)`, `path.dirname(p)`, `path.basename(p)`, `path.stem(p)`, `path.ext(p)`,
`path.normalize(p)`, `path.relative(target, start)` (rewriting links between documents),
`path.is_root_relative(p)`. Lexical, `/`-separated, no file access.

### 7.5 `hash` (D50)

`hash.sha256(v)`, `hash.blake3(v)`: `v` is `str` (as UTF-8) or `bytes`; the result is lower-case hex.

### 7.6 `time` (D60)

`time.parse(s)`: a time value (§4.1) from RFC 3339 text; fails on anything else. The value is the
instant: it shows itself in UTC or the local zone like any other time value.
There is no clock function: the only "now" is `ctx.now`.

## 8. Starlark (D51)

The extended dialect pinned in `src/lang.rs`, as in marklark: no `while`, top-level `for` allowed. On top
of the standard library: type annotations (allowed, not required, checked at run time), `struct`,
`record`, `enum`, `set`, `map`, `filter`, `partial`, `print` (stderr). Also `pprint` and
`debug` (stderr). Not available: `breakpoint`, `call_stack`, internals. `load()`: D14, spec §4.4.

## 9. Deliberately absent

- Writing anything but documents (D13; writing another file with the user's consent comes later).
- Running another command; `load()` shares code.
- State kept between runs, environment variables, randomness. (The clock is one value per run, D60; a
  time kept between runs is stored in the document by the script, D62.)
- Format knowledge in the host (D10).
- Asking the user anything.

## 10. Example

```python
"""Report broken relative links in Markdown documents.

Options:
  --fix-case   fix links that differ from an existing file only in letter case (not implemented)
"""

def main(ctx, docs: list) -> None:            # annotations are optional
    ctx.require(level=2)                       # reads the link targets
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
