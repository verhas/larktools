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

*Reasoning*: encoding would drop comments and layout; scripts edit such documents as text.

## D50. `hash` module (2026-12-02)

`hash.sha256`, `hash.blake3` on `str` or `bytes`, hex result.

## D51. Starlark extras (2026-12-02)

Type annotations (allowed, not required), `struct`, `record`, `enum`, `set`, `map`, `filter`,
`partial`; `print` to stderr (D36).

## D52. API version: `ctx.api`, `ctx.require_api(n)`; `ctx.command` (2026-12-02)

*Reasoning*: Starlark has no `try`, so a version number is the only way for a script to adapt to, or
refuse, an older larktools.

## D53. Host helpers for hot loops now (2026-12-02)

Character loops that are slow in pure Starlark on large documents get host helpers in the `text`
module from the first version, rather than after measuring.

## D54. Deterministic except one clock reading per run (2026-12-02)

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
