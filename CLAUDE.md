# larktools: orientation for agent sessions

## What this is

larktools is a planned Rust CLI + MCP server that runs user-managed, sandboxed Starlark scripts
("commands") on text documents. A script proposes the new content of the documents named on the
command line; larktools applies it. It is the companion of marklark (`~/github/marklark`): marklark keeps
marked regions of a Markdown document in step with their sources and refuses whole-document edits
(marklark D41); larktools does those edits (numbering chapters, aligning tables, …) without knowing any
of them. The host knows no document format; Markdown helpers are a Starlark library. See
[README.md](README.md).

**Status (2026-12-04): released (0.1.0 on 2026-12-04); everything in the spec is implemented.** Implemented: lookup of scopes,
commands and libraries (`src/lookup.rs`), the script API of docs/api.md at levels 1–3 (`src/script/`,
`src/time.rs`), apply / `--diff` / `--check` with the `--check` replay at stored times, `--partial`,
safe writes and `.bak`, filter mode, `-l`, `--which`, `-h COMMAND` (`src/run.rs`, `src/main.rs`),
packages `-i` / `-u` / `--uninstall` (`src/packages.rs`), the MCP server `--mcp`
(`src/mcp.rs`, rmcp as in marklark), glob expansion of document arguments on Windows (`src/glob.rs`). The file layer
(`src/fs.rs`) and data formats (`src/data.rs`) are copied from marklark. `tests/cli.rs` runs the binary;
the examples reproduce `examples/expected/`. The release setup is copied from marklark
(`.github/workflows/release.yml`, `.github/scripts/macos-sign.sh`, `npm/`, `pyproject.toml`,
[RELEASING.md](RELEASING.md), [INSTALL.md](INSTALL.md)); the one-time setup is done (secrets in the
GitHub environments, PyPI and npm trusted publishing; the npm package is `@verhas/larktools`, D75).
`./build.sh` drives building, local install, dry runs and releases; the workflow's `smoke` job installs
and runs every artifact (archives, wheels, npm) on Linux, macOS (Apple Silicon and Intel) and Windows before publishing
(`.github/scripts/smoke.sh`). Release notes: `docs/release-notes/<version>.md`. The repository is
public (github.com/verhas/larktools). The acceptance scripts in `examples/` were written against the spec and
verified under marklark's Starlark interpreter (same pinned `starlark-rust`), with a stand-in `ctx`.

## Read in this order

1. [docs/decisions.md](docs/decisions.md): what is settled and why (D1–D75). Do not re-litigate these
   unless the user raises them.
2. [docs/spec.md](docs/spec.md): the specification, decided except items marked [proposed]; §13 lists anything
   that becomes open. [docs/api.md](docs/api.md): the script API reference, fully decided (D66).
3. [docs/design.md](docs/design.md): goals and the path to the first release.
4. `examples/`: `.larktools/` (commands `number`, `align-tables`; library `markdown.star`), input
   documents in `docs/`, expected outputs in `expected/`. They are the acceptance tests for the host.

## Next steps

1. Nothing is open in the spec. Release with `./build.sh release X.Y.Z` after writing
   `docs/release-notes/X.Y.Z.md` (RELEASING.md).

## Conventions for this repository

- When a design decision is made, add it to `docs/decisions.md` (next `D` number, date, decision,
  reasoning), update `docs/spec.md`, and remove the item from its open list.
- New details the owner has not agreed to are marked **[proposed]** until they are; keep the labels
  accurate.
- Commit or push only when the user asks.

## Relationship to marklark and mdship

- Copy from marklark what applies (Starlark setup, confinement, gitignore and deny list, `load()`);
  extract a shared crate only when both have stabilised (D29). Do not modify marklark from this project.
- Release management follows marklark's `RELEASING.md`, with a separate macOS signing certificate (D33).
- mdship (`~/github/mdship`, Python) is the "god tool" this design avoids; take lessons
  (`~/github/marklark/docs/mdship-lessons.md`), not code.
