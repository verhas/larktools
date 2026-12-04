# Decision log

Decisions made with the project owner, with their reasoning. Open items are in
[design.md](design.md) §4 until a `spec.md` exists.

## D1. A runner for user-managed Starlark scripts (2026-12-02)

`larktools <command> <args…>` runs the Starlark script that implements `<command>`. The binary has no
built-in document commands.

*Reasoning*: marklark stays narrow (marklark D41); mdship became a "god tool" by collecting every
editing job. Here the jobs are scripts, so the tool stays small.

## D2. Scripts propose, larktools writes (2026-12-02)

A script never writes a file; it suggests modifications and larktools applies them.

## D3. Project root: the nearest parent directory with `.git` (2026-12-02)

larktools also knows each document's directory.

## D4. Three access levels, granted only on the command line (2026-12-02)

| Level | Flag | Script may |
|---|---|---|
| 1 (default) | `-a1` | read the argument files and suggest modifications to them |
| 2 | `-a2` | level 1 + read any project file it can name |
| 3 | `-a3` | level 2 + list (glob) project files |

The level is granted **solely by the user on the command line**. No configuration file, user or
project, can grant a level. A script that needs more than it was granted fails.

*Reasoning*: a cloned repository's configuration must not be able to widen what its own scripts may
read. A flag typed by the user is the only consent.

## D5. Secret files do not exist for scripts (2026-12-02)

Gitignored files and secret files (deny list, as marklark D34) do not exist as far as a script can
tell, at every level: reading one behaves exactly like reading a missing file, and listing never
returns one.

*Reasoning*: a script that can name `.env` at level 2 must not be able to read it, and "refused" would
still reveal that the file exists.

## D6. `~/.larktools` and `<project>/.larktools` are directories (2026-12-02)

Each holds structured content (configuration, commands, libraries, installed packages in their own
subdirectories); the exact layout is in the spec.

## D7. Installation from git with `-i` / `--install` (2026-12-02)

The source URL of an installed package is recorded in the user or project `.larktools` directory.

## D8. Entry point: `def main(ctx, docs)` (2026-12-02)

The script is called once; `docs` holds all the argument documents.

*Reasoning*: some jobs span files (numbering the chapters of a book kept one chapter per file).

## D9. Modifications are whole-file replacements (2026-12-02)

A script suggests the complete new text of a document; there are no range edits.

*Reasoning*: the documents are text files well under 1 MB; memory is plentiful next to that, and a
whole-text result is the simplest API with nothing to get wrong (no overlapping ranges, no offset
units). larktools computes the diff itself when it needs one.

## D10. No Markdown knowledge in the Rust host (2026-12-02)

larktools is a general text tool. Markdown helpers, if any, are a Starlark library (`markdown.star`),
not host functions.

*Reasoning*: keeps the host general and small; the helpers can evolve without a release.

## D11. Same project shape as marklark (2026-12-02)

Rust, a library with thin adapters, released from one tag to crates.io, PyPI, npm and GitHub Releases,
following marklark's `RELEASING.md`.

## D12. The level is checked by an API call, not declared (2026-12-02)

> The call is now `ctx.require(level=2)`, named arguments only (D59).

A script does not declare a level. It asks for one at run time (e.g. `ctx.require(2)`), usually at the
start, and fails with "rerun with -a2" if the user did not grant it. Level-2/3 functions called without
the level fail the same way.

*Reasoning*: the need can depend on the content: a script may need only level 1 for one document, level
2 when the document refers to another, level 3 when it refers to a wildcard.

## D13. Writes go to argument documents only, at every level (2026-12-02)

Levels widen reading only. *Later*: a script may ask larktools to write another file; the user is asked
interactively, naming the file, and a command-line option can suppress the question.

## D14. Command and library lookup order (2026-12-02)

`<project>/.larktools` → directories on the configured path / `LARKTOOLS_PATH` → `~/.larktools`, each
including its installed packages. A project command shadows a user command of the same name (safe:
levels come only from the command line, D4); `--which <cmd>` shows the file that would run.
`load("x.star", …)` searches `lib/` in the same order; `load("./x.star")` is relative to the loading file.

## D15. Layout: commands/ and lib/ under each .larktools (2026-12-02)

`commands/<name>.star`, `lib/*.star`, `installed/<package>/`, `config.toml`. Libraries such as
`markdown.star` are ordinary files in a `lib/` directory, user-written or installed; there is no separate
official library repository.

## D16. Apply by default; `--diff` and `--check` (2026-12-02)

`larktools ft doc.md` writes the changes. `--diff` shows them and writes nothing; `--check` writes
nothing and exits 1 if anything would change (for CI).

## D17. Result API: `ctx.replace(doc, text)` (2026-12-02)

*Superseded by D44*: the call is `ctx.propose`, once per document.

## D18. Script options: `--key=value` and bare `--flag` (2026-12-02)

After the command name, `--key=value` sets a string option and a bare `--flag` sets a boolean; `--`
ends the options. Everything else is a document. larktools' own flags come before the command name.
Options need no declaration.

## D19. Any file may be an argument; text is asked for (2026-12-02)

larktools does not restrict arguments to text. A script that needs text says so, e.g.
`ctx.accept("UTF-8")`, which fails if a document is not valid UTF-8. Line endings and BOM are kept
unless the script changes them.

## D20. Generic host functions (2026-12-02)

larktools provides `re` (regex), Unicode display width, json/toml/yaml parsing, and path helpers. All
are format-independent (D10).

## D21. No .git: a `.larktools` directory also marks the project root (2026-12-02)

The root is the nearest parent containing `.git` or `.larktools`; otherwise the current directory.

## D22. Arguments: globs, directories, secrets (2026-12-02)

- On Windows larktools expands glob arguments itself, so a script behaves the same on every OS. On
  Unix the shell expands; a quoted `'*.md'` is a file literally named `*.md`.
- A directory argument is an error. A script that works on a directory takes it as an option.
- A secret (deny list) never exists, even when named as an argument. A gitignored file named
  explicitly as an argument may be processed: the user named it.

## D23. Filter mode: `-` reads stdin and writes stdout (2026-12-02)

For editor integration. The project root comes from the current directory.

## D24. Built-in functions are flags (2026-12-02)

`-i/--install`, `-u/--update`, `--uninstall`, `-l/--list`, `--which`, `-h/--help [cmd]`,
`-V/--version`, `--mcp`. Every command name belongs to scripts.

## D25. Help text: the module docstring (2026-12-02)

It is the `-h <cmd>` text and the MCP tool description; `--list` shows its first line.

## D26. Failure writes nothing (2026-12-02)

Changes are applied only after `main` returns successfully. Exit codes are stable and documented.

## D27. Safe writes (2026-12-02)

Atomic per file (temp file + rename); if a document changed on disk while the script ran, nothing is
written; `.bak` when git does not hold the file's current content (`--bak` / `--no-bak`).

## D28. Packages (2026-12-02)

`-i <git-url>` installs a repository whose layout mirrors a `.larktools` directory (`commands/`,
`lib/`). It is cloned with the `git` command (user's credentials work), pinned to a commit recorded in
`config.toml`. Default scope is the **project** (`<root>/.larktools/installed`); `-g/--global` installs
into `~/.larktools`.

## D29. Copy from marklark now, extract a shared crate later (2026-12-02)

Starlark setup, confinement, gitignore and deny list, `load()` are copied; if both projects stabilise
with the same code, it moves into a shared crate.

## D30. No step limit yet (2026-12-02)

As in marklark. Ctrl-C works and nothing is written (D26).

## D31. MCP server in the first version (2026-12-02)

`larktools --mcp -aN` (a flag, per D24): each command is an MCP tool described by its docstring (D25). The level given when
the server starts is the user's grant for the session; the agent cannot ask for more. No `skill` command.

## D32. Examples and acceptance scripts in `examples/` (2026-12-02)

`examples/.larktools/commands` and `lib/` (with `markdown.star`): number chapters, align tables. The
tests run them.

## D33. Release identity (2026-12-02)

Reserve `larktools 0.0.0` on crates.io now (PyPI and npm with the first release). A new macOS Developer
ID certificate only for larktools' CI. No alias binary.

Crate name reserved 2026-12-02: placeholder `larktools 0.0.0` published on crates.io (manifest and a
one-line doc comment only). Release versions start at `0.1.0`.

## D34. Paths in scripts (2026-12-02)

A path a script passes to the host (`ctx.read`, `ctx.glob`, …) is relative to the document's directory.
A path starting with `//` is relative to the project root. Paths are normalised, and no path may end
outside the project root: `//../myProject/pom.xml` works when the root directory is named `myProject`,
and fails otherwise.

## D35. `ctx.accept` covers all documents; `doc.text` fails on binary (2026-12-02)

`ctx.accept("UTF-8")` checks every argument document and fails if one is not valid UTF-8. Without it,
`doc.text` still fails on a binary document; `doc.bytes` always works.

## D36. Messages go to stderr (2026-12-02)

`print`, warnings and errors go to stderr, so stdout carries only the document in filter mode (D23).
Exit codes are stable (D26); the table is in the spec.

## D37. MCP: the agent chooses apply, diff or check (2026-12-02)

There is no default; the mode is a required argument, and the agent passes what the user asked for.

## D38. Packages are namespaces (2026-12-02)

Two commands cannot have the same name in one directory, as they would be the same file. Commands of
an installed package are named `<package>::<command>`; an unqualified name that more than one package
provides must be qualified: `larktools markdown::ft mydoc.md`.

## D39. Install: follow a branch or pin a version, chosen by CLI options (2026-12-02)

Both are supported; the user chooses at install time and can change the choice later.

## D40. Glob expansion: Unix-compatible, minus ignored and secret files (2026-12-02)

larktools' own glob expansion (Windows arguments, `ctx.glob`) follows Unix shell syntax and semantics,
and skips gitignored and secret files. A Unix shell does not skip them; a gitignored file passed by
the shell is accepted (D22), a secret never is (D5).

## D41. Files are objects; relative reads hang off the file (2026-12-02)

`doc.file(path)` returns a lazy, read-only file object with the same members as a document (`text`,
`bytes`, `path`, …), relative to that document's directory (D34); `ctx.file("//…")` takes root paths
only. `glob` returns file objects too.

*Reasoning*: one shape for everything; the caller chooses text or bytes; the relative base is explicit.

## D42. A missing file fails; `exists()` checks (2026-12-02)

`f.file(path)` stops the script if the file does not exist (or is a secret, which looks the same,
D5). `f.exists(path)` is for scripts that expect absence.

*Reasoning*: a reference to nothing is an error, never silently empty (mdship lesson).

## D43. Line endings and BOM: normalised in `text`, restored on write (2026-12-02)

`text` has no BOM and `\n` line endings; a `str` result is written back with the document's CRLF (if
used throughout) and BOM. Mixed endings are not normalised. `bytes` is always raw.

## D44. A document is finished by `ctx.propose` or `ctx.checked`, exactly once (2026-12-02)

`ctx.propose(doc, content)` gives the command's new content for the document; `ctx.checked(doc)` says
the command looked at it and proposes no change. Each document must be finished exactly once: using a
finished document in any way (its content, its relative reads, a second `propose`/`checked`) is an
error, and a document neither proposed nor checked when `main` returns is an error ("what did the
command do with it?"). Supersedes D17. *The calls moved to the document (D55) and a third outcome was
added (D56).*

*Reasoning*: the name says what the command produces, not what larktools does with the file
(interface, not implementation): under `--diff` and `--check` nothing is replaced. Finishing makes
the script's handling of every document explicit and catches forgotten documents and stale reads.

## D45. Typed options; unknown options are errors (2026-12-02)

> Without a default the option is mandatory (D58).

`ctx.option(name, default)` converts to the type of `default` with uniform error messages. An option
given on the command line that the script never asked for is an error at the end; nothing is written.

*Reasoning*: keeps D18 (no declarations) and still catches typos like `--widht=80`.

## D46. `ctx.error` collects errors (2026-12-02)

`ctx.error(message, file, line)` reports and lets the script continue; at the end nothing is written
and the exit code is 2. `fail()` still stops at once.

*Reasoning*: lint-like commands report every problem in one run.

## D47. `re`: Python names and semantics, Rust regex syntax (2026-12-02)

`re.search`, `match`, `fullmatch`, `finditer`, `findall`, `sub` (string or function replacement),
`split`, `escape`; match objects with `group`, `groups`, `groupdict`, `start`, `end`, `span`.

*Reasoning*: agents write Python fluently; Rust regex has no back-references or look-around but runs
in linear time, so no pattern can hang a run.

## D48. `text` module (2026-12-02)

`text.width` (display columns), `text.pad`, `text.normalize`, plus host helpers for loops that are slow
in Starlark (D53).

## D49. Data formats: JSON both ways, TOML and YAML decode only (2026-12-02)

> XML decode added in D65.

*Reasoning*: encoding would drop comments and layout; scripts edit such documents as text.

## D50. `hash` module (2026-12-02)

`hash.sha256`, `hash.blake3` on `str` or `bytes`, hex result.

## D51. Starlark extras (2026-12-02)

Type annotations (allowed, not required), `struct`, `record`, `enum`, `set`, `map`, `filter`,
`partial`; `print` to stderr (D36).

## D52. API version: `ctx.api`, `ctx.require_api(n)`; `ctx.command` (2026-12-02)

> `ctx.require_api(n)` is replaced by `ctx.require(api=n)` (D59).

*Reasoning*: Starlark has no `try`, so a version number is the only way for a script to adapt to, or
refuse, an older larktools.

## D53. Host helpers for hot loops now (2026-12-02)

Character loops that are slow in pure Starlark on large documents get host helpers in the `text`
module from the first version, rather than after measuring.

## D54. Deterministic except one clock reading per run (2026-12-02)

> Revised: `ctx.now` is a field (D60); the second paragraph (the script compares and keeps the old
> timestamp) is superseded by D62–D64: `--check` replays the run at the document's stored time.

A script's result depends only on its inputs (documents, readable files, options) and on **one clock
reading**, taken when the run starts: `ctx.now()` returns that same instant on every call, in UTC and
in local time with its time zone. `--now=<time>` or the `SOURCE_DATE_EPOCH` environment variable fixes
the instant (tests, reproducible builds). Randomness and environment variables stay out.

A command that records a time ("information was fetched 2026-12-02 13:42") updates it only when the
rest of the document changed: it builds the new content with the old timestamp in place, compares,
and then either finishes the document as checked or puts in the new time and proposes. larktools
does not know which characters are the time; the script does, because it wrote them. A library helper
does this in one call.

*Reasoning*: documents legitimately show when their content was taken from a project file ("fetched":
read at level 2 and copied in). Full determinism ruled that out; it protected `--check`, idempotence,
golden-file tests and clean diffs, and the pattern above keeps all four: the timestamp only moves when
the content does, and tests fix the clock. Supersedes "pure and deterministic" in api.md §1.

## D55. Finishing and messages are methods of the document (2026-12-02)

`doc.propose(content)` and `doc.checked()` replace `ctx.propose(doc, …)` and `ctx.checked(doc)`.
Messages about a file are methods of the file: `f.warn(message, line=None)`, `f.error(message,
line=None)`; `ctx.warn` / `ctx.error` remain for messages about no particular file. After a document is
finished, every use of it is an error, messages included.

*Reasoning*: only documents can be changed (D13): other files simply have no `propose`, so the rule is
built into the objects instead of checked at run time. Being finished is the document's own state, and
`doc.propose(new)` says what the command does.

## D56. Third outcome: `doc.failed(message)` (2026-12-02)

A document ends in exactly one of: **proposed** (`doc.propose(content)`), **checked**
(`doc.checked()`: nothing to change, fine), **failed** (`doc.failed(message)`: no new content, and not
fine). `doc.error(...)` records a finding and leaves the document open; a document with errors ends as
failed whichever way it is finished, so `doc.failed(message)` is one more error plus finishing.

*Reasoning*: "report an error, then call `checked`" contradicted itself; lint-like commands need a
result that says "looked at it, and it is not OK". `failed`, not `fail`: Starlark's `fail()` stops the
whole script, `doc.failed` does not; and it reads as a result, like `checked`.

## D57. Failures: process everything, write nothing by default; `--partial` writes the rest (2026-12-02)

A failed document does not stop the run: the script goes on, so one run reports every failure. When
any document failed (or `ctx.error` was called), nothing is written and the exit code is 2. With
`--partial`, the proposed documents that did not fail are written anyway; failed documents are left
untouched; the exit code is still 2. A script that stops (`fail()`, a runtime error, a level not granted,
an unknown option) writes nothing, `--partial` or not: its documents' state is unknown.

*Reasoning*: all-or-nothing is the safe default (a half-applied renumbering of a book is worse than
none); a fixer over many independent files may still want the good ones written, and asks for it.
Refines D26 and D46.

## D58. An option without a default is mandatory (2026-12-02)

`ctx.option(name)` without a default makes `--name=value` mandatory: if it is missing, the script stops
with "`<command>`: `--name` is required" and nothing is written. The value is a `str`; the named-only
argument `type` (`int`, `bool`, `list`) converts it as a default of that type would (D45). Bare
`--name` with no value is an error for a mandatory option unless `type = bool`.

*Reasoning*: a missing default already says "there is no sensible value"; a separate call to declare
mandatory options would be ceremony, and the error message stays uniform.

## D59. `ctx.require(level=n, api=n)`, named arguments only (2026-12-02)

One call checks both: `ctx.require(level=2)`, `ctx.require(api=2)`, `ctx.require(level=2, api=2)`.
Positional arguments are an error. `ctx.require_api` is gone. Refines D12 and D52.

*Reasoning*: `ctx.require(2)` did not say what 2 is; with named arguments the call reads as what it
checks, and one function covers both checks.

## D60. `ctx.now` is a read-only field; Windows file time; sub-second precision (2026-12-02)

`ctx.now` is the run's time: the system clock when the run started, or the time given by `--now` or
`SOURCE_DATE_EPOCH`. It has the same value throughout the run (under `--check`, see D63). It is a field,
not a method, because it is one fixed value. A time value has `t.epoch` (seconds since 1970-01-01 UTC)
and `t.filetime` (100 ns steps since 1601-01-01 UTC, the Windows `FILETIME`), so the clock is read with
sub-second precision. `time.parse(s)` makes a time value from RFC 3339 text, for `time_generated` (D62).

*Reasoning*: a method suggested that each call reads the clock. `filetime` was asked for; it needs
precision below a second to mean anything.

## D61. `=` is needed for script options only (2026-12-02)

larktools' own options take their value either way, `--now TIME` or `--now=TIME`; the documentation
writes `--now TIME`. Script options need `--name=value`, because larktools cannot know whether a
script option takes a value (D18).

*Reasoning*: larktools' own options are declared, so the parser knows which take a value. Writing them
without `=` also makes the two kinds look different on a command line.

## D62. `time_generated(ctx, doc)` and `doc.time` (2026-12-02)

A command may define `def time_generated(ctx, doc)` next to `main`. It returns the time the document's
content was last generated, as stored by the command in the document itself (or elsewhere: hence
`ctx`), or `None`. If it is defined, larktools calls it for every document before running `main`;
`doc.time` is the result, and `None` if it returned `None` or is not defined. It may read the document
and, with the level granted, other files; it must not finish the document.

A library provides it for a format: a command takes it with an explicit
`load("markdown.star", "time_generated")`, which puts the function into the command's namespace as if
defined there. There is no wildcard load.

*Reasoning*: the time belongs to the document's content, and only the format knows where it is stored
(D10), so the script reads it. Many commands of one format share the reader, so it lives in the
format's library and costs a command one line. An explicit load, not a wildcard: larktools looks for
the function by its name, so with a wildcard a library gaining a `time_generated` would silently change
every command that imports it.

## D63. `--check` replays at the stored time; apply and `--diff` do not (2026-12-02)

With `--check`, `ctx.now` is the document's stored time (`doc.time`), so the run reproduces the
document exactly if no input changed; larktools compares the whole proposed content. A document with
no stored time is checked with the run's time (the clock, `--now` or `SOURCE_DATE_EPOCH`).
When documents have different stored times, larktools runs `main` once per distinct time
and judges each document only in the run with its own time; messages about a document come from that
run. If the first run never reads `ctx.now`, the others are skipped, as they would be identical.

Apply and `--diff` run once, with the run's time. Whether to change the stored time is the script's
decision: it has `doc.time` to compare with, and usually writes `ctx.now` only when the content around
it changed. `--now TIME` replaces only the clock; it never overrides a stored time in `--check`.

*Reasoning*: larktools cannot tell a content change from a time change, and in general neither can the
script (the time may be spread around the document or mixed into computed text). Replaying with the
old time can: equal output means nothing but the clock moved. Apply and `--diff` need no replay: they
produce the document as of now. Supersedes the second paragraph of D54.

## D64. `markdown.star` reads and writes the time in the front matter (2026-12-02)

The example library provides `time_generated(ctx, doc)`, reading a `generated` key from the YAML front
matter, and helpers to read the front matter and to set one key in it (adding the front matter if
there is none), so a command stores `ctx.now` with one call. The key is `generated`, the
value an RFC 3339 string in double quotes; a command wanting another key defines its own
`time_generated` with the library's reader. The `stamp.star` example is removed.

*Reasoning*: front matter is where Markdown keeps metadata; the host still knows no Markdown (D10).

The key and value format were accepted on 2026-12-03 (owner).

## D65. `xml.decode`, with marklark's conventions (2026-12-02)

`xml.decode(s, xmlns=None)` joins the decode-only formats of D49. The result follows marklark's
`xml()`: wrapped in the root element's name, attributes as `@name`, text as `_text` or the element
itself, repeated elements as lists, namespaces stripped unless mapped by `xmlns` (then `name_local`),
key clashes an error, DTDs refused. No encoder.

*Reasoning*: project files a script reads are often XML (`pom.xml`, `.csproj`); D49 left it out by
omission. The same conventions as marklark (D29) let a user move code between a CODE block and a
command, and decode-only follows D49's reasoning.

## D66. Proposed API details accepted (2026-12-02)

Accepted as written in api.md: the `TZ` override of the local time zone; one `--check` run per
distinct stored time, judging each document in its own run (D63); `list` and `None` option defaults;
`ctx.error` blocks writing even with `--partial`; `text.leading` and `text.split_unescaped`; more
format-neutral hot-loop helpers as libraries need them; `pprint` and `debug`; the `digits`
argument of `t.iso`; reading `ctx.options` marks every option as used.

An unread option is reported as unknown (D45), but the message must not claim a misspelling: a valid
option can go unread because another option given makes it pointless. The message is "`--start` was not used by
`number` (misspelled, or not valid with the other options given)". Scripts are advised to read all
options first and reject such combinations themselves (api.md §5).

## D67. Proposed spec details accepted (2026-12-02)

Accepted as written in spec.md: zero documents allowed, a file named twice and a Windows glob matching
nothing are usage errors (§3.3); resolving unqualified command names and the name syntax (§4.2); the
search path format, `LARKTOOLS_PATH` first (§4.3); the `load()` details (§4.4); symlinks resolved, a
target outside the root missing (§6.2); the glob syntax (§6.4); the package options (§8.1); the
`config.toml` format (§8.3); the MCP tool shape (§9); the exit code values (§10). The spec has no
proposed items left.

## D68. Project packages: commit `config.toml`, not the checkouts (2026-12-02)

In the project scope, `.larktools/config.toml` is committed and `.larktools/installed/` is gitignored.
After a clone, `larktools -u` installs the missing packages. A command from a package that is not
installed fails with "run larktools -u"; larktools never fetches on its own.

*Reasoning*: nested git checkouts in a repository are awkward (submodules or vendored copies); the
config records exactly what to install, pinned commit included, so `-u` reproduces it.

## D69. No dependencies between packages (2026-12-02)

A package declares no dependencies and larktools resolves none: installing one package never installs
another. A package using another names it in `load()` (`load("markdown::markdown.star", …)`) and says
in its README what to install; the user installs it, in any scope. A load naming a package that is
not installed stops the script with a message naming both. No version constraints between packages;
`ctx.require(api=n)` covers the larktools version.

*Reasoning*: packages are small script collections; resolution, version ranges and conflicts would
make larktools a package manager, the kind of growth the god-tool lesson warns about. The explicit
`pkg::` in `load()` makes a missing package obvious and the error message precise. Revisit if real
packages show a need.

## D70. Package details; `--hash`; installed packages are not edited in place (2026-12-03)

The package details proposed while implementing (spec §8.1) are accepted. Two changes:

- The option pinning a commit is `--hash=SHA`, not `--commit`: on a larktools command line
  `--commit` reads as if larktools committed something. The config key is `hash` as well.
- larktools uses a package only as installed. Before any code of a package runs (a command, or a
  library loaded from it), the checkout must be exactly the commit recorded in `config.toml`, with no
  local changes; otherwise the command stops and names the remedy. `-u` refuses such a checkout too.
  The exception is the package's developer, who marks the package with `develop = true` in its
  `config.toml` entry, edits it in place and tests without committing; `-u` leaves such a package
  alone.

*Reasoning*: the checkouts exist so that upgrade and downgrade need no network and git does the work,
not to be edited. A locally modified package is suspicious: it runs on the user's documents under the
name of code the user reviewed or trusted. Developing a package in place is legitimate but
exceptional, so it is an explicit, visible flag.

A package directory that is not a git clone of its own is refused even with `develop = true`; a
developer working without git also sets `nogit = true` (allowed only with `develop`). The messages
name the flag that would allow what was refused, and the restore command (owner, 2026-12-03).
*Reasoning*: `develop` relaxes "exactly the recorded commit" for a clone; files without any git
history are a further step, so it takes a second explicit flag.

## D71. Package check: project-only `develop`, a fingerprint, and a switch (2026-12-03)

- `develop` and `nogit` are accepted only in a project's own `.larktools/config.toml`. Developers
  develop in their project's `.larktools`, not in the user scope.
- A change is anything `git status` shows; a stray file that is not part of the repository is an
  error too, unless the package is a developer's.
- An unlisted directory under `installed/` stays refused.
- larktools keeps a blake3 fingerprint of each package's files in `config.toml`. When the files match
  it, git is not run; when they differ, git checks the clone, and if it passes the fingerprint is
  updated.
- The check can be switched off with `verify = false`: at the top of the project config, at the top
  of the user config, or for one package in its entry. Without git on PATH, a package that needs the
  git check is refused with a message that says git is missing and names these switches.
- Exit codes stay: 2 when a run is refused, 3 when `-u` refuses. The messages stay as they are.

*Reasoning*: the fingerprint makes the common case (nothing changed) cheap and independent of git;
git is needed only to judge a change. Some users cannot or do not want to run git, or accept the risk;
the switch lets them, at the scope they choose. `develop` in the user scope would relax the check for
every project silently; in the project config it is visible in review.

Accepted later the same day: the fingerprint is stored in `config.toml` (committed in a project, so a
change shows in review) and reads CRLF as LF. A developer's package is not checked for changes at
all; a `.git` in its directory (unless `nogit`) is checked without running git. `-i` without a URL
installs the listed packages whose checkout is missing, at the recorded commits, and leaves the others
alone; the "not installed" messages point to it (`larktools -g -i` for the user scope).

## D72. `__` in names only at the start or the end (2026-12-03)

Command and package names are lowercase letters, digits, `_` and `-`, starting with a letter, a digit
or `_`; `__` may appear only in a leading or trailing run of `_` (`__x__`, `_x`, `x_` are names;
`a__b` is not). A package name does not end with `_`. This refines the `[a-z0-9][a-z0-9_-]*` of
D14/D38. Names that break the rule are refused by the lookup, by `-i` (`--name=N` suggested) and in a
`config.toml` package entry.

*Reasoning*: the MCP tool name of `pkg::ft` is `pkg__ft` (`:` is not allowed in tool names, and the
Claude API allows no `.`). With `__` inside names, a local command `a__b` and the package command
`a::b` would be the same tool, and one would be hidden. With the rule, an interior `__` in a tool name
is always the package separator: the package name has no `__` inside and does not end with `_`, so
`pkg_::_ft` and `pkg::__ft` cannot both exist. Leading and trailing `__` stay allowed (owner,
2026-12-03); the trailing `_` of package names is the one restriction that this needs.

`-` stays allowed (owner, 2026-12-03): command names read naturally with it (`align-tables`, as with
`git cherry-pick`); package names are taken from repository names, which often contain `-`
(`md-tools`), so forbidding it would force `--name=N` on many installs; MCP and the Claude API allow
`-` in tool names. A name cannot start with `-` (after any leading `_`), so it never looks like an
option. `a-b` and `a_b` are different names; they may confuse but cannot hide each other, so they
are not refused.

## D73. Package check and MCP server details accepted (2026-12-03)

The implementation details proposed in spec §8.2 (the package check) and §9 (the MCP server) are
accepted as written:

- Package check: `git status --porcelain --ignored --untracked-files=all`, so git-ignored files count;
  a package must be a git clone of its own (`.git` in its directory and git's top level there); the
  check runs once per package per invocation; a developer's package needs only a `.git`, no git.
- MCP: the structured result `{status, exit_code, changed, messages, diff}`, failed runs and malformed
  calls as tool errors (never protocol errors); option values (`true` a flag, `false` left out,
  numbers as text, lists refused); documents relative to the server's directory, `-` refused; server
  options `-aN`, `--now`, `--bak` / `--no-bak`, `--partial` fixed for the session, `--diff`, `--check`,
  a command or documents refused at start; the command looked up again on every call, no
  `tools/list_changed` notification.

*Reasoning*: reviewed by the owner after the implementation; nothing in spec §13 remains open.

## D74. Windows glob expansion details; no expansion over MCP (2026-12-03)

The details proposed in spec §3.3 are accepted: an argument with `*`, `?` or `[` is a pattern; POSIX
`sh` filename expansion plus `**`, no brace expansion; `\` separates directories, `[*]` makes a glob
character literal; leading dots, gitignored and secret files as in D40; matches sorted and spelled as
the shell would (literal directory part as typed, the user's separator); the directory part must lie
in the project; `..` after a glob character and a trailing separator are usage errors; no match is
exit 3 (corrected 2026-12-04: written here as exit 4, which contradicted the exit-code table of spec §10); a file matched and also named is "named twice". Over MCP, documents are paths on every OS and
are not expanded (spec §9).

*Reasoning*: the expansion stands in for a Unix shell on Windows, so it follows POSIX `sh` (braces
are a separate shell step), adapted only where Windows paths force it (`\`). An agent has no shell
and can list files itself; expanding there would make one path mean several files.

## D75. The npm package is `@verhas/larktools` (2026-12-04)

The main npm package is published as `@verhas/larktools`, next to the platform packages
`@verhas/larktools-<platform>`. The command it installs stays `larktools`; crates.io and PyPI keep
the name `larktools`.

*Reasoning*: npm refused the first publish of `larktools` as "too similar to existing package
lark-tools" (an unrelated, abandoned package of Lark/Feishu deploy scripts, one version from 2023).
The similarity rule is automatic; the scope is what npm suggests and matches the platform packages.

## D76. A command needs at least one document (2026-12-04)

Running a command without documents is a usage error (exit 3) with an example:
"no documents given: name the documents for `number`, for example `larktools number docs/*.md`". Over
MCP, `documents` must have at least one path. This replaces "zero documents is allowed" of D67.

*Reasoning*: a command proposes content for its documents; without any it can do nothing, and no
user means that. A silent success hides the mistake (a glob the shell expanded to nothing, a
forgotten argument).

## D77. Messages for users, not for script authors (2026-12-04)

- A script stopped by `fail()` or by a host function's refusal shows the command's message and its
  place in the script (`  (at <file>:<line>)`), not a traceback. Other errors are bugs in the script:
  the traceback stays, with a note saying so. `LARKTOOLS_TRACEBACK=1` shows the traceback always.
- `--help` starts with the version.
- An unknown command's error says how to get it. When no command is installed in any scope (a new
  user), whatever the name, it suggests the starter package:
  `larktools -i https://github.com/verhas/larktools-markdown`; otherwise `larktools -l` and
  `larktools -i <git-url>`. `-l` with nothing installed says the same. larktools knows only the
  starter package's URL (`STARTER_PACKAGE` in `src/lookup.rs`), not its commands: it suggests no
  package for a particular command name (owner, 2026-12-04).

*Reasoning* (owner, 2026-12-04): a traceback answers the script author's question, not the user's;
`fail()` is how a script talks to its user. A new user's first command fails because nothing is
installed, and the message should say how to start.

## D78. `ctx.output`: a command's output on stdout (2026-12-04)

Query commands (list the headings, print a section, read front matter) answer with text, and until
now a script could only change documents and print messages on stderr (D36). Decided (owner,
2026-12-04):

- `ctx.output(text)` writes `text` and a newline to the command's output. The command line prints the
  output on stdout after the run, also after a `--diff`; the MCP result carries it as `output`.
- The output is shown when the script runs to its end, also if documents failed (exit 2); a script
  that stops (`fail()`, D57) shows none. `--check` shows none: it judges documents, and its runs may
  be replays at other times (D63).
- Filter mode (`-`, D23): stdout carries the output instead of the unchanged document, so
  `cat a.md | larktools list-headings -` works. A command that both changes the document and writes
  output fails (exit 2), as only one can go to stdout.
- Not in `time_generated`.
- The script API version becomes 2 (`ctx.api`, D52); a command that uses `ctx.output` calls
  `ctx.require(api=2)` so an older larktools says so instead of "no attribute".

*Reasoning*: the larktools-markdown port of mdship's `list-headings`, `get-section`, `get-lines`,
`get-paragraphs` and `frontmatter-get` needs it; through MCP these are how an agent reads a small part
of a document instead of the whole. One channel for the whole run, not one per document, as the
command decides the format (JSON for `list-headings`, text for `get-section`).


## D79. Aliases: short command names on the command line (2026-12-04)

Decided (owner, 2026-12-04):

- A package may give its commands short names, in the `[aliases]` table of a `config.toml` at the
  package's root: `fg = "frontmatter-get"`. larktools reads the table when it looks up a name; it
  runs no script for it.
- Aliases are for the command line only. MCP neither lists nor accepts them: an agent gets one tool
  per command, under its full name.
- larktools does not add aliases to a command's help. A docstring may mention them; that is up to
  the script.

Details (approved by the owner, 2026-12-04):

- A scope's own `config.toml` (project, search path, user) takes an `[aliases]` table too, for the
  user's own short names. Its targets are command names as typed (`reflow`, `markdown::reflow`). A
  package's targets are the package's own commands, unqualified.
- An alias may carry options, as git aliases do: `slb = "reflow --width=0"`. They come before the
  user's options, and the user's option of the same name wins. An alias holds no documents.
- A command always wins over an alias of the same name, in any scope. Otherwise aliases are looked up
  as commands are (§4.2): scopes in order; in a scope, its own aliases first, then its packages'. An
  alias that several packages of one scope define is ambiguous, and `pkg::fg` names one of them. An
  alias names a command, never another alias.
- `-l` lists the usable aliases after the commands (`markdown::fg  project  alias of
  markdown::frontmatter-get`); `-h fg` names the command and shows its help; `--which fg` shows its
  file.

*Reasoning*: mdship users type `fg`, `gs`, `lh`. A small `.star` file per short name would clutter
`commands/`, double the MCP tool list, and need a script run to find. A table in the configuration
the package already ships is read without running anything; agents do not need short names.
