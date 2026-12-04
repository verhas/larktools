# larktools specification

Everything here is decided with the owner except items marked **[proposed]**; the `D` numbers point to
the reasoning in [decisions.md](decisions.md). Open items are collected in §13.

## 1. Purpose [decided]

larktools runs user-managed Starlark scripts ("commands") that propose new content for the documents
named on the command line; larktools applies the proposals (D1, D2). It is the companion of marklark:
marklark keeps marked regions in step with their sources; larktools does the whole-document edits
marklark refuses to do (numbering chapters, aligning tables, …). The Rust host knows no document
format (D10).

## 2. Terms

- **Project root** [decided] (D3, D21): the nearest directory at or above the current directory that
  contains `.git` or `.larktools`; otherwise the current directory.
- **Document**: a file named as an argument (or stdin, `-`). Only documents can be modified (D13).
- **Scope** [decided] (D14): a directory holding commands, in lookup order: `<project root>/.larktools`,
  the directories on the search path (§4.3), `~/.larktools`.
- **Package** [decided] (D28, D38): a git repository installed into a scope; its commands are named
  `<package>::<command>`.
- **Level** [decided] (D4): what a script may read; granted only on the command line.

## 3. Command line

### 3.1 Synopsis [decided] (D16, D18, D24)

```text
larktools [-a1|-a2|-a3] [--diff|--check] [--bak|--no-bak] [--partial] [--now TIME] COMMAND [SCRIPT-OPTION]... [--] [DOCUMENT]...
larktools [-g] -i URL [--branch=B | --tag=T | --hash=SHA] [--name=N]     install a package
larktools [-g] -i                                                       install the listed, missing packages
larktools [-g] -u [PACKAGE]... [--branch=B | --tag=T | --hash=SHA]       update packages
larktools [-g] --uninstall PACKAGE
larktools -l                     list commands (name, scope, first docstring line)
larktools --which COMMAND        show the file that would run
larktools -h [COMMAND]           larktools help, or the command's docstring
larktools -V
larktools --mcp [-a1|-a2|-a3]    MCP server on stdio
```

larktools' own options come **before** `COMMAND`; those with a value take it as `--now TIME` or
`--now=TIME` (D61). After it, `--key=value` is a string option and a bare `--key` a boolean option for
the script (here `=` is required); `--` ends the options; everything else is a document (D18).
Options need no declaration.

### 3.2 Modes [decided] (D16)

- default: apply the changes;
- `--diff`: print a unified diff of every changed document to stdout, write nothing;
- `--check`: write nothing, exit 1 if any document would change. The run replays each document at its
  stored generation time, so a document whose inputs did not change is up to date even if it shows a
  time (D63).
- `--partial`: when some documents failed, still write the proposals of the others (D57).

### 3.3 Documents [decided] (D19, D22, D40, D76)

- Any file may be a document, text or binary.
- A directory is an error. A script that works on a directory takes it as an option and reads it at
  level 3.
- A secret (deny list, §6.3) never exists, even when named. A gitignored file named explicitly is
  accepted.
- On Windows, larktools expands arguments that contain glob characters, with Unix shell syntax and
  semantics, skipping gitignored and secret files (§6.4). On Unix the shell expands; a quoted `'*.md'`
  is a file named `*.md`.
- At least one document is required: without one there is nothing to do, so it is a usage error that
  shows an example (D76). The same file named twice is a usage error.
  A glob that matches nothing on Windows is an error (as in zsh), not a literal.
- Details of the Windows expansion (`src/glob.rs`, D74):
  - An argument is a pattern when it contains `*`, `?` or `[`. The syntax is POSIX `sh` filename
    expansion plus `**` (any number of directories, as in zsh): `*`, `?`, `[…]`, `[!…]`. Braces are
    not expanded (brace expansion is not part of POSIX `sh` globbing).
  - `\` separates directories, as Windows users type it; a glob character is made literal with
    brackets: `[*]`, `[[]`.
  - `*` and `?` do not match a leading `.` unless the pattern spells it; gitignored and secret files
    are skipped (D40). The matches are sorted and spelled as the shell would: the literal directory
    part as typed, then the matched path, with the separator the user typed (`docs\*.md` gives
    `docs\a.md`).
  - The literal directory part may be absolute or contain `..`, but must lie in the project. `..`
    after a glob character, and a pattern ending in a separator (matching directories), are usage
    errors. No match is a usage error too (exit 3, as §10 says), "no matches (gitignored and secret files are skipped)".
  - A file matched by a glob and also named on its own is "named twice", as on Unix.

### 3.4 Filter mode [decided] (D23)

`-` as the only document reads stdin and writes the result to stdout (unchanged input if the script
proposes no change; the command's output instead, if it wrote any with `ctx.output`, D78). The document's directory, for relative paths, is the current directory. `--diff` and
`--check` work as usual.

## 4. Commands, packages, libraries

### 4.1 Layout of a scope [decided] (D6, D15)

```text
.larktools/
  config.toml            search path, installed packages (§8.4)
  commands/<name>.star   commands of this scope
  lib/<name>.star        libraries for load()
  installed/<package>/   package checkouts; each mirrors this layout (commands/, lib/)
```

### 4.2 Command names [decided] (D14, D38, D72)

A scope's own commands are named by their file name: `commands/ft.star` is `ft`. A package's commands
are `<package>::<command>`. Scopes are searched in order (§2); the first scope with a match wins, so a
project command shadows a user command.

Within one scope, an unqualified name means the scope's own command if there is one;
otherwise the package command of that name if exactly one package has it; if several do, larktools
refuses and lists the qualified names. A qualified name `pkg::ft` searches the scopes for the package.
Command and package names are made of lowercase letters, digits, `_` and `-`; they start with a letter,
a digit or `_`, and contain `__` only at the start or the end (`__x__` is a name, `a__b` is not). A
package name does not end with `_`. So the MCP tool name `pkg__ft` of `pkg::ft` (§9) names exactly one
command (D72).

### 4.3 Search path [decided] (D14, D67)

`path = ["dir", …]` in a `config.toml` and the environment variable `LARKTOOLS_PATH` (OS path-list
syntax) add scopes between the project and the user scope; `LARKTOOLS_PATH` comes first.

### 4.4 `load()` [decided] (D14, D67)

`load("markdown.star", "headings")` searches `lib/` in the same scope order as commands. Inside a
package, the package's own `lib/` is searched first. `load("pkg::markdown.star", …)` names a package's
library. `load("./x.star", …)` and `load("../x.star", …)` are relative to the loading file. A library's
top level may only define functions and constants. Load cycles are errors.

### 4.5 Aliases [decided] (D79)

A package names short forms of its commands in the `[aliases]` table of the `config.toml` at its
root; larktools reads it during lookup, without running a script:

```toml
[aliases]
fg = "frontmatter-get"
gs = "get-section"
```

- Aliases work on the command line only; MCP neither lists nor accepts them.
- A command's help does not list its aliases; its docstring may.
- A scope's own `config.toml` takes `[aliases]` too; its targets are names as typed
  (`markdown::reflow`), a package's are its own commands.
- An alias may carry options, `slb = "reflow --width=0"`; they come before the
  user's, and the user's option of the same name wins. No documents.
- A command always wins over an alias. Otherwise aliases are looked up as commands
  (§4.2): scopes in order; in a scope its own aliases, then its packages'; one alias in several
  packages of a scope is ambiguous (`pkg::fg` names one). An alias never names an alias.
- `-l` lists the usable aliases after the commands; `-h ALIAS` names the command
  and shows its help; `--which ALIAS` its file.

### 4.6 Help [decided] (D25, D77)

A command's module docstring is its help text (`-h COMMAND`), its MCP tool description, and its first
line is its `-l` summary. A command without a docstring is listed with an empty summary.

`--help` starts with `larktools X.Y.Z`. An unknown command's error says how to get one (D77):

- when no command is installed in any scope (a new user), whatever the name: install the starter
  package, `larktools -i https://github.com/verhas/larktools-markdown`, or write one in
  `.larktools/commands/<name>.star`; `-l` says the same. larktools knows only this URL, not the
  package's commands;
- otherwise: `larktools -l` and `larktools -i <git-url>`.

## 5. Script API

### 5.1 Language [decided] (D51)

Starlark via `starlark-rust`, the same pinned version and dialect as marklark (extended dialect, no
`while`), with type annotations, `struct`, `record`, `enum`, `set`, `map`, `filter`, `partial`. No I/O,
environment or network except through the API; the time is one value per run, `ctx.now` (D54, D60). No step limit for now (D30).

### 5.2 The API [decided] (D8, D41–D53)

The full reference is [api.md](api.md). In short:

- `def main(ctx, docs)`, called once with all documents in argument order (D8).
- Documents and other files are objects with `path`, `text` (normalised line endings, D43), `lines`,
  `bytes`, and relative reads `file()`, `exists()` (level 2) and `glob()` (level 3) (D41, D42).
- Every document is finished exactly once: `doc.propose(content)`, `doc.checked()` or
  `doc.failed(message)`; a finished document cannot be used again, and an unfinished one is an error
  (D44, D55, D56). Messages about a file are its methods: `f.warn`, `f.error` (D55).
- `ctx.option(name, default)` gives typed options; without a default the option is mandatory; unknown
  options are errors (D45, D58).
- `ctx.now`: the run's time, UTC and local with time zone; `--now` / `SOURCE_DATE_EPOCH` fix it (D60).
- An optional `def time_generated(ctx, doc)`, defined or loaded from a library, reads the time a
  document's content was generated (`doc.time`); `--check` replays at that time (D62, D63).
- `ctx.warn`, `ctx.error` for messages about no file (D46), `ctx.require(level=n, api=n)` (D59),
  `ctx.accept("UTF-8")`, `ctx.api`, `ctx.command` (D52).
- `ctx.output(text)` writes the command's answer to stdout (MCP: `output`); not under `--check`
  (D78).
- Host modules: `re` (Python names, Rust syntax, D47), `text` (width, padding, normalisation, hot-loop
  helpers, D48, D53), `json`, `toml`/`yaml`/`xml` decode (D49, D65), `path`, `hash` (D50), `time.parse` (D60).
- A failed document does not stop the run. If any document failed or `ctx.error` was called, nothing
  is written, unless `--partial` writes the documents that did not fail; a script that stops writes
  nothing (D26, D57).

## 6. Access

### 6.1 Levels [decided] (D4, D12, D13)

| Level | Flag | Reads | Lists |
|---|---|---|---|
| 1 (default) | `-a1` | the documents | — |
| 2 | `-a2` | + any project file by path | — |
| 3 | `-a3` | + any project file by path | `glob` |

At every level only documents can be written. The level comes only from the command line (or the
`--mcp` start line); no configuration can grant one. A script gets the level the user gave, not less.

### 6.2 Paths [decided] (D34)

Relative paths are relative to the document's directory (`f.file`, `f.exists`, `f.glob`); `//` paths are
relative to the project root. After lexical normalisation a path must lie inside the project root:
`//../myProject/pom.xml` works if the root directory is named `myProject`. Symlinks are
resolved, and a target outside the root is treated as a missing file.

### 6.3 Secrets [decided] (D5, D22)

Gitignored files (every `.gitignore` under the root, git present or not, like marklark D34), files in
`.git/`, and the deny list (`.env`, `.env.*`, `*.pem`, `*.key`, `id_rsa*`, `id_dsa*`, `id_ecdsa*`,
`id_ed25519*`) do not exist for scripts: reading behaves like reading a missing file, and `glob` never
returns them. Exception: a gitignored file named as a document is a document; a secret never is.

### 6.4 Globs [decided] (D40, D67)

Unix shell syntax: `*` and `?` (not matching `/`, nor a leading `.`), `[...]`, `**` for any number of
directories (as zsh and bash `globstar`). Gitignored and secret files are skipped. Results sorted.

## 7. Applying changes [decided] (D16, D26, D27)

- A document is changed if its proposed content differs from what was read; unchanged documents are
  not touched.
- Nothing is written unless `main` returns successfully and no document failed; with `--partial`, the
  documents that did not fail are written (D57).
- Before writing, every changed document is checked against the content that was read; if any changed
  on disk meanwhile, nothing is written.
- Each file is written atomically (temporary file in the same directory, then rename).
- A `.bak` copy is written unless git holds the file's current content (tracked, no staged or unstaged
  changes); `--bak` / `--no-bak` override.

## 8. Packages

### 8.1 Install, update, uninstall [decided] (D28, D39, D67, D70)

- `-i URL` clones with the `git` command into `<scope>/installed/<name>`; the default scope is the
  project, `-g` the user. The name is the URL's last path segment without `.git`; `--name=N` overrides.
- `--branch=B` (or no option: the default branch) **follows** the branch: `-u` moves to its newest
  commit. `--tag=T` or `--hash=SHA` **pins**: `-u` leaves the package alone. `-u PACKAGE --tag=…`
  (or `--branch`, `--hash`) changes the choice.
- `-u` without names updates every package of the scope.
- `-i` without a URL installs the packages `config.toml` lists whose checkout is missing, each at its
  recorded commit, and leaves the installed ones as they are ("already installed at …; left alone").
  It is what a user runs after cloning a project; `-u` would also move the packages that follow a
  branch. `-u` installs missing checkouts the same way.
- `--uninstall PACKAGE` removes the checkout and the config entry.
- In the project scope, only `config.toml` is committed; `.larktools/installed/` is gitignored. After a
  clone, `larktools -i` installs the packages listed in `config.toml` that are missing. A command from
  a package that is not installed fails with "package `markdown` is not installed: run larktools -i"
  (`larktools -g -i` for a user-scope package).
  larktools never fetches on its own (D68).
- `-i` refuses a package that is already installed in the scope (use `-u`), and a repository with
  neither `commands/` nor `lib/`; a failed install leaves nothing behind. When the name is taken by a
  package from another URL, the message names that URL and suggests `--name=N`.
- In the project scope, larktools adds `/installed/` to `.larktools/.gitignore`.
- A missing checkout is cloned by `-u` at the commit recorded in `config.toml`;
  `-u PACKAGE --branch=B` (or `--tag`, `--hash`) moves it as well.
- `--branch`, `--tag`, `--hash` may follow the package names: `-u greet --tag v1`.
- A `git` failure (network, unknown ref) exits 4; a bad request exits 3.

### 8.2 Installed packages are not edited in place [decided] (D70, D71)

A package is used only as installed. Before any code of a package runs (its command, or a library
loaded from it), larktools checks the checkout; it must be exactly the commit recorded as `hash` in
`config.toml`, with no local changes. Otherwise, the command stops (exit 2) before running any of it,
and `-u` refuses to touch the checkout (exit 3):

```
package `greet` has local changes (commands/hello.star). larktools runs a package only exactly as
installed. Delete .larktools/installed/greet and run larktools -i to restore it; or, if you develop
the package, set `develop = true` in [packages.greet] of .larktools/config.toml
```

What counts as a change is anything `git status` shows, a file that is not part of the repository
included, and a checked-out commit other than `hash`. A directory under `installed/` that
`config.toml` does not list is refused the same way.

**Fingerprint.** `-i` and `-u` record a blake3 fingerprint of the package's files as `blake3` in the
entry. It covers every file except `.git`, by relative path and content, with CRLF read as LF so that
a Windows checkout gives the same value. `config.toml` is committed in a project, so a changed
fingerprint shows in review, as `develop` does. Before a package runs, larktools compares the files with it; when they match, git is not run.
When they differ, or no fingerprint is recorded, git checks the clone; if it passes (a clean clone at
the recorded commit), larktools records the new fingerprint and says so on stderr. Without git on PATH
such a package is refused, and the message names the switches below.

**Switching the check off.** `verify = false` at the top of the project's `.larktools/config.toml`
(this project), at the top of `~/.larktools/config.toml` (every project of the user), or in a
package's entry (that package) turns the check off. `-u` still refuses a checkout with local changes:
it would move them.

**Developers.** The exception is the package's developer: with `develop = true` in the package's
entry, local changes and another commit are allowed, and `-u` leaves the package alone, so the
developer edits and tests in place. The package directory must still be a git clone of its own; a developer who works without git
sets `nogit = true` as well (`nogit` without `develop` is a config error). `develop` and `nogit` are
accepted only in a project's own `.larktools/config.toml`: a developer develops a package installed in
a project, not in the user scope. Each refusal says which flags would allow it:

```
package `greet` is not a git checkout: .larktools/installed/greet has no .git of its own. larktools
runs a package only as installed by larktools -i: a git clone at the commit recorded in
.larktools/config.toml. Delete .larktools/installed/greet and run larktools -i to install it. If you
develop the package there without git, set both `develop = true` and `nogit = true` in
[packages.greet] of .larktools/config.toml
```

```
package `greet` is marked `develop = true`, but .larktools/installed/greet is not a git checkout (it
has no .git of its own). `develop = true` allows local changes in a git clone of the package; it does
not allow files without git. If you develop the package without git on purpose, add `nogit = true` to
[packages.greet] of .larktools/config.toml; otherwise delete .larktools/installed/greet and run
larktools -i
```

Exit codes: 2 when a run is refused, 3 when `-u` refuses.

- Details of the implementation (D73):
  - `git status` is run as `git status --porcelain --ignored --untracked-files=all`, so git-ignored
    files count too. "A git clone of its own" means a `.git` in the package directory and git's top
    level there, so git never answers for an enclosing repository.
  - The check runs once per package per invocation. A developer's package is not checked for
    changes; without `nogit`, a `.git` in its directory is all that is required, so it needs no git.
  - `verify` must be `true` or `false`; anything else is a config error.

### 8.3 Dependencies between packages [decided] (D69)

Packages declare no dependencies, and larktools resolves none: installing a package never installs
another. A package that uses another one names it in `load()`, `load("markdown::markdown.star", …)`,
and its README says which packages to install. The user installs them, in any scope: a package is
found through the usual scope order (§2), so a user-scope `markdown` serves every project.

When a load names a package that is not installed, the script stops (exit 2) with
"`docs::toc` loads `markdown::markdown.star`, but package `markdown` is not installed". There are no
version constraints between packages; a package that needs a newer larktools says so with
`ctx.require(api=n)` (D59).

Why: managing versions and dependencies (resolution, version ranges, conflicts, upgrades) is complex,
and not worth it for the purpose. Packages are small collections of scripts;
installing what a README lists is simple, and a missing package is reported precisely.

### 8.4 `config.toml` [decided] (D67, D70)

```toml
path = ["~/work/lark-scripts"]
verify = false                  # optional: switch the package check off (§8.2)

[packages.markdown]
url = "git@github.com:verhas/larktools-markdown.git"
branch = "main"                 # or: tag = "v1.2"; neither: pinned to hash
hash = "4f2c…"                  # the checked-out commit
blake3 = "9a1e…"                # fingerprint of the files (§8.2)
develop = true                  # optional, project config only: the developer edits it in place
nogit = true                    # optional, with develop: the directory need not be a git clone
verify = false                  # optional: no check for this package (§8.2)

[aliases]                       # short command names, command line only (§4.5, D79)
slb = "markdown::reflow --width=0"
```

## 9. MCP [decided] (D31, D37, D67)

`larktools --mcp -aN` serves on stdio; the level is fixed for the session. Each command is a tool
(name: `ft`, or `pkg__ft` for `pkg::ft`, as MCP tool names allow no `:`; aliases are not tools, D79; the naming rule of §4.2 keeps
it unambiguous, D72), described by its docstring,
with input `{documents: [path…] (at least one, D76), options: {name: str|bool}, mode: "apply"|"diff"|"check"}`; `mode` is
required, so the agent passes what the user asked for. Option values are strings as on the command
line (a list option is comma-separated); the script converts them (D45). Results: changed documents, the diff for
`diff`, warnings, the error. The command list is rescanned on every `tools/list`.

- Details of the implementation (`src/mcp.rs`, D73):
  - The result is a structured tool result: `{status, exit_code, changed, messages, output, diff}`.
    - `status` is `ok`, `changes` (check found changes), `script_error`, `usage_error` or
      `file_error`, from the exit code (§10).
    - `changed` lists the documents written (apply) or that would change (diff, check).
    - `messages` are the lines the command line prints on stderr: warnings, errors, `updated`.
    - `output` is what the command wrote with `ctx.output`, present when it wrote something (D78).
    - `diff` is present for mode `diff` only.
    - A run that fails (exit 2 or more) is returned as a tool error (`isError`), with the same
      content, so the agent reads the message. A malformed call (no mode, an unknown argument,
      `options` that are not strings) is a `usage_error` the same way, never a protocol error.
  - Options: `true` is an option given without a value, `false` leaves it out, and a number is
    taken as its text. A list is refused, with a message to comma-separate it. A leading `--` in an
    option name is tolerated.
  - Documents are relative to the directory the server runs in. `-` (standard input) is refused, as
    stdin carries the protocol.
  - Documents are paths on every OS (D74): no glob expansion over MCP, since no shell is involved;
    the agent lists the files itself.
  - Options given to the server apply to every call: `-aN`, `--now`, `--bak` / `--no-bak`,
    `--partial`. `--diff`, `--check`, a command or documents are refused at start, since the agent
    chooses them per call. Without `--now`, each call takes `SOURCE_DATE_EPOCH` or the clock.
  - A call looks the command up again, so a command added or a package installed while the server
    runs is served, and a removed one gives "list the tools again". The server sends no
    `tools/list_changed` notification.

## 10. Messages and exit codes [decided] (D26, D36, D67)

Everything except the document (filter mode), the diff (`--diff`) and the command's output
(`ctx.output`, D78) goes to stderr.

When a script stops (D77), `fail("…")` and a host function's refusal (a level not granted, a file
missing) are shown as the command's message with its place in the script, without a traceback:

```text
larktools-markdown::number: --levels=1-7: Markdown heading levels are 1 to 6; give N-M with N <= M, for example --levels=2-4
  (at .larktools/installed/larktools-markdown/commands/number.star:25)
larktools: `larktools-markdown::number` stopped; nothing written
```

Any other error is a bug in the script: the traceback is kept, with the note that the script is at
fault, not the documents or options. `LARKTOOLS_TRACEBACK=1` shows the traceback always.

| Code | Meaning |
|---|---|
| 0 | success (changes applied, or nothing to change) |
| 1 | `--check`: a document would change |
| 2 | a document failed, `ctx.error` was called, or the script stopped (`fail`, runtime error, level not granted, `accept` failed, unknown option, unfinished document) |
| 3 | usage error (bad options, unknown or ambiguous command, no documents, directory argument, no glob match) |
| 4 | file error (cannot read or write, changed on disk while running) |

## 11. Architecture [decided] (D11, D29)

A library (`src/lib.rs`) with the logic, over a file-system abstraction for tests (as marklark's
`MemoryFs` / `DiskFs`); `src/main.rs` (CLI) and the MCP server are thin adapters. Code is copied from
marklark where it applies (Starlark setup, confinement, gitignore and deny list, `load()`).

## 12. Later [decided as a direction] (D13)

A script may ask to write a file that is not a document; larktools asks the user, naming the file; a
command-line option suppresses the question.

## 13. Open

Nothing is open.
