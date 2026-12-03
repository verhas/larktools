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
larktools [-g] -i URL [--branch=B | --tag=T | --commit=SHA] [--name=N]   install a package
larktools [-g] -u [PACKAGE]... [--branch=B | --tag=T | --commit=SHA]     update packages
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

### 3.3 Documents [decided] (D19, D22, D40)

- Any file may be a document, text or binary.
- A directory is an error. A script that works on a directory takes it as an option and reads it at
  level 3.
- A secret (deny list, §6.3) never exists, even when named. A gitignored file named explicitly is
  accepted.
- On Windows, larktools expands arguments that contain glob characters, with Unix shell syntax and
  semantics, skipping gitignored and secret files (§6.4). On Unix the shell expands; a quoted `'*.md'`
  is a file named `*.md`.
- Zero documents is allowed (`docs` is empty). The same file named twice is a usage error.
  A glob that matches nothing on Windows is an error (as in zsh), not a literal.

### 3.4 Filter mode [decided] (D23)

`-` as the only document reads stdin and writes the result to stdout (unchanged input if the script
proposes no change). The document's directory, for relative paths, is the current directory. `--diff` and
`--check` work as usual.

## 4. Commands, packages, libraries

### 4.1 Layout of a scope [decided] (D6, D15)

```text
.larktools/
  config.toml            search path, installed packages (§8.3)
  commands/<name>.star   commands of this scope
  lib/<name>.star        libraries for load()
  installed/<package>/   package checkouts; each mirrors this layout (commands/, lib/)
```

### 4.2 Command names [decided] (D14, D38)

A scope's own commands are named by their file name: `commands/ft.star` is `ft`. A package's commands
are `<package>::<command>`. Scopes are searched in order (§2); the first scope with a match wins, so a
project command shadows a user command.

Within one scope, an unqualified name means the scope's own command if there is one;
otherwise the package command of that name if exactly one package has it; if several do, larktools
refuses and lists the qualified names. A qualified name `pkg::ft` searches the scopes for the package.
Command and package names are `[a-z0-9][a-z0-9_-]*`.

### 4.3 Search path [decided] (D14, D67)

`path = ["dir", …]` in a `config.toml` and the environment variable `LARKTOOLS_PATH` (OS path-list
syntax) add scopes between the project and the user scope; `LARKTOOLS_PATH` comes first.

### 4.4 `load()` [decided] (D14, D67)

`load("markdown.star", "headings")` searches `lib/` in the same scope order as commands. Inside a
package, the package's own `lib/` is searched first. `load("pkg::markdown.star", …)` names a package's
library. `load("./x.star", …)` and `load("../x.star", …)` are relative to the loading file. A library's
top level may only define functions and constants. Load cycles are errors.

### 4.5 Help [decided] (D25)

A command's module docstring is its help text (`-h COMMAND`), its MCP tool description, and its first
line is its `-l` summary. A command without a docstring is listed with an empty summary.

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

### 8.1 Install, update, uninstall [decided] (D28, D39, D67)

- `-i URL` clones with the `git` command into `<scope>/installed/<name>`; the default scope is the
  project, `-g` the user. The name is the URL's last path segment without `.git`; `--name=N` overrides.
- `--branch=B` (or no option: the default branch) **follows** the branch: `-u` moves to its newest
  commit. `--tag=T` or `--commit=SHA` **pins**: `-u` leaves the package alone. `-u PACKAGE --tag=…`
  (or `--branch`, `--commit`) changes the choice.
- `-u` without names updates every package of the scope.
- `--uninstall PACKAGE` removes the checkout and the config entry.
- In the project scope, only `config.toml` is committed; `.larktools/installed/` is gitignored. After a
  clone, `larktools -u` installs the packages listed in `config.toml` that are missing. A command from
  a package that is not installed fails with "package `markdown` is not installed: run larktools -u".
  larktools never fetches on its own (D68).
- [proposed] Details of the implementation:
  - `-i` refuses a package that is already installed in the scope (use `-u`), and a repository with
    neither `commands/` nor `lib/`; a failed install leaves nothing behind.
  - In the project scope, larktools adds `/installed/` to `.larktools/.gitignore`.
  - `-u` refuses a checkout with local changes. A missing checkout is cloned at the commit recorded in
    `config.toml`; `-u PACKAGE --branch=B` (or `--tag`, `--commit`) moves it as well.
  - `--branch`, `--tag`, `--commit` may follow the package names: `-u greet --tag v1`.
  - A `git` failure (network, unknown ref) exits 4; a bad request exits 3.

### 8.2 Dependencies between packages [decided] (D69)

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

### 8.3 `config.toml` [decided] (D67)

```toml
path = ["~/work/lark-scripts"]

[packages.markdown]
url = "git@github.com:verhas/larktools-markdown.git"
branch = "main"                 # or: tag = "v1.2" / commit = "…"
commit = "4f2c…"                # the checked-out commit
```

## 9. MCP [decided] (D31, D37, D67)

`larktools --mcp -aN` serves on stdio; the level is fixed for the session. Each command is a tool
(name: `ft`, or `pkg__ft` for `pkg::ft`, as MCP tool names allow no `:`), described by its docstring,
with input `{documents: [path…], options: {name: str|bool}, mode: "apply"|"diff"|"check"}`; `mode` is
required, so the agent passes what the user asked for. Option values are strings as on the command
line (a list option is comma-separated); the script converts them (D45). Results: changed documents, the diff for
`diff`, warnings, the error. The command list is rescanned on every `tools/list`.

## 10. Messages and exit codes [decided] (D26, D36, D67)

Everything except the document (filter mode) and the diff (`--diff`) goes to stderr.

| Code | Meaning |
|---|---|
| 0 | success (changes applied, or nothing to change) |
| 1 | `--check`: a document would change |
| 2 | a document failed, `ctx.error` was called, or the script stopped (`fail`, runtime error, level not granted, `accept` failed, unknown option, unfinished document) |
| 3 | usage error (bad options, unknown or ambiguous command, directory argument, no glob match) |
| 4 | file error (cannot read or write, changed on disk while running) |

## 11. Architecture [decided] (D11, D29)

A library (`src/lib.rs`) with the logic, over a file-system abstraction for tests (as marklark's
`MemoryFs` / `DiskFs`); `src/main.rs` (CLI) and the MCP server are thin adapters. Code is copied from
marklark where it applies (Starlark setup, confinement, gitignore and deny list, `load()`).

## 12. Later [decided as a direction] (D13)

A script may ask to write a file that is not a document; larktools asks the user, naming the file; a
command-line option suppresses the question.

## 13. Open

1. Review the [proposed] package details in §8.1, filled in while implementing the package
   commands.
