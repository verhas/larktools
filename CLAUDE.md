# larktools: orientation for agent sessions

## What this is

larktools is a planned Rust CLI + MCP server that runs user-managed, sandboxed Starlark scripts
("commands") on text documents. A script proposes the new content of the documents named on the
command line; larktools applies it. It is the companion of marklark (`~/github/marklark`): marklark keeps
marked regions of a Markdown document in step with their sources and refuses whole-document edits
(marklark D41); larktools does those edits (numbering chapters, aligning tables, …) without knowing any
of them. The host knows no document format; Markdown helpers are a Starlark library. See
[README.md](README.md).

**Status (2026-12-02): design settled; Cargo skeleton only.** `larktools -V` and `-h` work; every
other call says "not implemented yet". `src/lang.rs` pins the Starlark dialect (marklark's) and tests
that the examples parse; `src/exit.rs` holds the exit codes. The release setup is copied from marklark
(`.github/workflows/release.yml`, `.github/scripts/macos-sign.sh`, `npm/`, `pyproject.toml`,
[RELEASING.md](RELEASING.md), [INSTALL.md](INSTALL.md)); its one-time setup (tokens, trusted
publishers, a new signing certificate) is not done. The repository is public (github.com/verhas/larktools). The acceptance scripts in `examples/` were written against the spec and
verified under marklark's Starlark interpreter (same pinned `starlark-rust`), with a stand-in `ctx`.

## Read in this order

1. [docs/decisions.md](docs/decisions.md): what is settled and why (D1–D40). Do not re-litigate these
   unless the user raises them.
2. [docs/spec.md](docs/spec.md): the specification. Sections are labelled **[decided]** or
   **[proposed]**; proposed parts are the author's leaning, not agreed. §13 lists what is open.
3. [docs/design.md](docs/design.md): goals and the path to the first release.
4. `examples/`: `.larktools/` (commands `number`, `align-tables`; library `markdown.star`), input
   documents in `docs/`, expected outputs in `expected/`. They are the acceptance tests for the host.

## Next steps

1. The owner reviews the [proposed] parts of the spec and §13.
2. Publish the crates.io placeholder `larktools 0.0.0` (needs a token with `publish-new`).
3. Implement in this order: lookup and config → Starlark runner with level 1, `ctx.replace`,
   apply/`--diff`/`--check` (the examples must pass) → levels 2–3 → filter mode → `-i`/`-u` → MCP.

## Conventions for this repository

- When a design decision is made, add it to `docs/decisions.md` (next `D` number, date, decision,
  reasoning), update `docs/spec.md`, and remove the item from its open list.
- Keep `[decided]` / `[proposed]` labels in the spec accurate.
- Commit or push only when the user asks.

## Relationship to marklark and mdship

- Copy from marklark what applies (Starlark setup, confinement, gitignore and deny list, `load()`);
  extract a shared crate only when both have stabilised (D29). Do not modify marklark from this project.
- Release management follows marklark's `RELEASING.md`, with a separate macOS signing certificate (D33).
- mdship (`~/github/mdship`, Python) is the "god tool" this design avoids; take lessons
  (`~/github/marklark/docs/mdship-lessons.md`), not code.
