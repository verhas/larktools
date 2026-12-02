# larktools specification

Sections are labelled **[decided]** (agreed with the owner; the `D` numbers point into
[decisions.md](decisions.md)) or **[proposed]** (the author's leaning, open for review). Open items are
collected in §13.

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
larktools [-a1|-a2|-a3] [--diff|--check] [--bak|--no-bak] COMMAND [SCRIPT-OPTION]... [--] [DOCUMENT]...
larktools [-g] -i URL [--branch=B | --tag=T | --commit=SHA] [--name=N]   install a package
larktools [-g] -u [PACKAGE]... [--branch=B | --tag=T | --commit=SHA]     update packages
larktools [-g] --uninstall PACKAGE
larktools -l                     list commands (name, scope, first docstring line)
larktools --which COMMAND        show the file that would run
larktools -h [COMMAND]           larktools help, or the command's docstring
larktools -V
larktools --mcp [-a1|-a2|-a3]    MCP server on stdio
```

larktools' own options come **before** `COMMAND`. After it, `--key=value` is a string option and a bare
`--key` a boolean option for the script; `--` ends the options; everything else is a document (D18).
Options need no declaration.

### 3.2 Modes [decided] (D16)

- default: apply the changes;
- `--diff`: print a unified diff of every changed document to stdout, write nothing;
- `--check`: write nothing, exit 1 if any document would change.

### 3.3 Documents [decided] (D19, D22, D40)

- Any file may be a document, text or binary.
- A directory is an error. A script that works on a directory takes it as an option and reads it at
  level 3.
- A secret (deny list, §6.3) never exists, even when named. A gitignored file named explicitly is
  accepted.
- On Windows, larktools expands arguments that contain glob characters, with Unix shell syntax and
  semantics, skipping gitignored and secret files (§6.4). On Unix the shell expands; a quoted `'*.md'`
  is a file named `*.md`.
- [proposed] Zero documents is allowed (`docs` is empty). The same file named twice is a usage error.
  A glob that matches nothing on Windows is an error (as in zsh), not a literal.

### 3.4 Filter mode [decided] (D23)

`-` as the only document reads stdin and writes the result to stdout (unchanged input if the script
replaces nothing). The document's directory, for relative paths, is the current directory. `--diff` and
`--check` work as usual.

## 4. Commands, packages, libraries

### 4.1 Layout of a scope [decided] (D6, D15)

```text
.larktools/
  config.toml            search path, installed packages (§8.2)
  commands/<name>.star   commands of this scope
  lib/<name>.star        libraries for load()
  installed/<package>/   package checkouts; each mirrors this layout (commands/, lib/)
```

### 4.2 Command names [decided] (D14, D38)

A scope's own commands are named by their file name: `commands/ft.star` is `ft`. A package's commands
are `<package>::<command>`. Scopes are searched in order (§2); the first scope with a match wins, so a
project command shadows a user command.

[proposed] Within one scope, an unqualified name means the scope's own command if there is one;
otherwise the package command of that name if exactly one package has it; if several do, larktools
refuses and lists the qualified names. A qualified name `pkg::ft` searches the scopes for the package.
Command and package names are `[a-z0-9][a-z0-9_-]*`.

### 4.3 Search path [decided] (D14) / format [proposed]

`path = ["dir", …]` in a `config.toml` and the environment variable `LARKTOOLS_PATH` (OS path-list
syntax) add scopes between the project and the user scope; `LARKTOOLS_PATH` comes first.

### 4.4 `load()` [decided] (D14) / details [proposed]

`load("markdown.star", "headings")` searches `lib/` in the same scope order as commands. Inside a
package, the package's own `lib/` is searched first. `load("pkg::markdown.star", …)` names a package's
library. `load("./x.star", …)` and `load("../x.star", …)` are relative to the loading file. A library's
top level may only define functions and constants. Load cycles are errors.

### 4.5 Help [decided] (D25)

A command's module docstring is its help text (`-h COMMAND`), its MCP tool description, and its first
line is its `-l` summary. A command without a docstring is listed with an empty summary.

## 5. Script API

### 5.1 Language [decided] (D2 of marklark, D29) / dialect [proposed]

Starlark via `starlark-rust`, the same pinned version and dialect as marklark (extended dialect, no
`while`, `struct()` available). No I/O, time, environment or network except through the host functions
below. No step limit for now (D30).

### 5.2 Entry point [decided] (D8)

```python
def main(ctx, docs):
    ...
```

`main` is called once with all documents, in argument order. Changes are applied only if it returns
without failing (D26).

### 5.3 Documents [decided] (D19, D35) / fields [proposed]

| Field | Meaning |
|---|---|
| `doc.path` | the path as given on the command line (`"-"` for stdin) |
| `doc.root_path` | the root-relative path, `//docs/a.md` (`None` for stdin) |
| `doc.text` | the content as `str`; **fails** if it is not valid UTF-8 |
| `doc.bytes` | the content as `bytes`; always works |
| `doc.is_text` | whether `doc.text` would work |
| `doc.read(path)`, `doc.exists(path)` | level 2, relative to this document (§6.2) |
| `doc.glob(pattern)` | level 3, relative to this document (§6.2) |

[proposed] Line endings and BOM: `doc.text` has the BOM removed and `\r\n` turned into `\n`. When a
`str` replacement is applied, the document's original convention is restored: CRLF if it used CRLF
throughout, and the BOM if it had one. A document with mixed line endings is given unchanged (with
`\r` visible). A `bytes` replacement is written as is.

### 5.4 The context [decided] (D12, D17, D35) / signatures [proposed]

| Function | Meaning |
|---|---|
| `ctx.options` | dict of script options: `str` values for `--key=value`, `True` for `--key` |
| `ctx.level` | the granted level, 1–3 |
| `ctx.require(n)` | fail with "rerun with -aN" unless level ≥ n |
| `ctx.accept("UTF-8")` | fail unless every document is valid UTF-8 |
| `ctx.replace(doc, content)` | propose `content` (`str` or `bytes`) as the document's new content; the last call per document wins |
| `ctx.read(path)`, `ctx.exists(path)` | level 2; `path` must start with `//` |
| `ctx.glob(pattern)` | level 3; `pattern` must start with `//`; returns sorted `//` paths |
| `ctx.warn(message, doc=None, line=None)` | a warning on stderr, with `path:line` when given |

`print` writes to stderr; `fail(message)` stops the script; nothing is written (D26, D36).

Calling a level-2 or level-3 function without the level fails like `ctx.require` (D12).

### 5.5 Host modules [decided] (D20) / signatures [proposed]

All are pure functions: no file access.

- `re` (Rust `regex` syntax): `re.search(pattern, s)` → `None` or a match; `re.find_all(pattern, s)` →
  list of matches; `re.is_match(pattern, s)`; `re.sub(pattern, replacement, s, count=0)` (replacement uses
  `$1` / `${name}`); `re.split(pattern, s)`; `re.escape(s)`. A match has `start`, `end` (character offsets,
  consistent with Starlark string indexing), `text`, `groups` (list, `None` for unmatched), `named` (dict).
- `display_width(s)`: terminal columns of `s` (East Asian wide and emoji count 2, combining marks 0).
- `json.encode(v)`, `json.decode(s)`; `toml.decode(s)`; `yaml.decode(s)`.
- `path.join(a, b, …)`, `path.dirname(p)`, `path.basename(p)`, `path.stem(p)`, `path.ext(p)`,
  `path.normalize(p)`, `path.relative(target, start)`: lexical, `/`-separated on every OS.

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

Relative paths are relative to the document's directory (`doc.read`, `doc.glob`); `//` paths are
relative to the project root. After lexical normalisation a path must lie inside the project root:
`//../myProject/pom.xml` works if the root directory is named `myProject`. [proposed] Symlinks are
resolved, and a target outside the root is treated as a missing file.

### 6.3 Secrets [decided] (D5, D22)

Gitignored files (every `.gitignore` under the root, git present or not, like marklark D34), files in
`.git/`, and the deny list (`.env`, `.env.*`, `*.pem`, `*.key`, `id_rsa*`, `id_dsa*`, `id_ecdsa*`,
`id_ed25519*`) do not exist for scripts: reading behaves like reading a missing file, and `glob` never
returns them. Exception: a gitignored file named as a document is a document; a secret never is.

### 6.4 Globs [decided] (D40) / syntax [proposed]

Unix shell syntax: `*` and `?` (not matching `/`, nor a leading `.`), `[...]`, `**` for any number of
directories (as zsh and bash `globstar`). Gitignored and secret files are skipped. Results sorted.

## 7. Applying changes [decided] (D16, D26, D27)

- A document is changed if its proposed content differs from what was read; unchanged documents are
  not touched.
- Nothing is written unless `main` returns successfully.
- Before writing, every changed document is checked against the content that was read; if any changed
  on disk meanwhile, nothing is written.
- Each file is written atomically (temporary file in the same directory, then rename).
- A `.bak` copy is written unless git holds the file's current content (tracked, no staged or unstaged
  changes); `--bak` / `--no-bak` override.

## 8. Packages

### 8.1 Install, update, uninstall [decided] (D28, D39) / options [proposed]

- `-i URL` clones with the `git` command into `<scope>/installed/<name>`; the default scope is the
  project, `-g` the user. The name is the URL's last path segment without `.git`; `--name=N` overrides.
- `--branch=B` (or no option: the default branch) **follows** the branch: `-u` moves to its newest
  commit. `--tag=T` or `--commit=SHA` **pins**: `-u` leaves the package alone. `-u PACKAGE --tag=…`
  (or `--branch`, `--commit`) changes the choice.
- `-u` without names updates every package of the scope.
- `--uninstall PACKAGE` removes the checkout and the config entry.

### 8.2 `config.toml` [proposed]

```toml
path = ["~/work/lark-scripts"]

[packages.markdown]
url = "git@github.com:verhas/larktools-markdown.git"
branch = "main"                 # or: tag = "v1.2" / commit = "…"
commit = "4f2c…"                # the checked-out commit
```

## 9. MCP [decided] (D31, D37) / shape [proposed]

`larktools --mcp -aN` serves on stdio; the level is fixed for the session. Each command is a tool
(name: `ft`, or `pkg__ft` for `pkg::ft`, as MCP tool names allow no `:`), described by its docstring,
with input `{documents: [path…], options: {name: str|bool}, mode: "apply"|"diff"|"check"}`; `mode` is
required, so the agent passes what the user asked for. Results: changed documents, the diff for
`diff`, warnings, the error. The command list is rescanned on every `tools/list`.

## 10. Messages and exit codes [decided] (D26, D36) / values [proposed]

Everything except the document (filter mode) and the diff (`--diff`) goes to stderr.

| Code | Meaning |
|---|---|
| 0 | success (changes applied, or nothing to change) |
| 1 | `--check`: a document would change |
| 2 | the script failed (`fail`, runtime error, level not granted, `accept` failed) |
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

1. Review the [proposed] parts above.
2. Project-scope packages: commit `.larktools/installed/` (nested git checkouts) or only
   `config.toml`, with `installed/` gitignored and `larktools -u` installing missing packages after a
   clone? Leaning: the latter; a command from a package that is not installed fails with "run
   larktools -u". larktools never fetches on its own.
