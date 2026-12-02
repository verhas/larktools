# larktools: design goals and open questions

Status (2026-12-02): **the design is settled; coding can start.** Every decision is in
[decisions.md](decisions.md) (D1–D40); the specification is [spec.md](spec.md).

## 1. Why larktools exists

marklark keeps *marked* parts of a Markdown document in step with their sources, and nothing else
(marklark D41: "no transform or rewrite functions … a separate tool may help"). Many real document jobs
are edits of human-written text: numbering chapters, aligning tables in the source, inserting marklark
inline-value markers, renaming a term, fixing heading levels. mdship did all of these itself and became
a "god tool". larktools does them without knowing about any of them: **every command is a
user-managed Starlark script**; larktools is the sandboxed runner that applies what the script proposes.

## 2. Design goals

1. **A runner, not a feature collection** (D1). New jobs are new scripts, not new releases. The host
   does not know Markdown (D10); `markdown.star` is a script library.
2. **Scripts propose, the host writes** (D2, D9, D17): `ctx.replace(doc, text)` with the whole new text;
   applied only if `main` succeeds (D26), atomically and safely (D27).
3. **Least privilege, granted only by the user on the command line** (D4, D12): three read levels,
   writes only to argument documents (D13), secrets never exist (D5, D22).
4. **Hermetic Starlark** (`starlark-rust`, as pinned in marklark) with generic host functions: regex,
   display width, json/toml/yaml, paths (D20).
5. **Shareable scripts**: packages from git, project scope by default (D28).
6. **Usable by agents**: MCP server, docstring as tool description (D25, D31).
7. **Same shape as marklark** (D11, D29, D33).

## 3. Sketch of a script

```python
"""Number the chapters and sections of Markdown documents.

Options: --start=N  first chapter number (default 1).
"""
load("markdown.star", "headings")          # from a lib/ directory (D14)

def main(ctx, docs):
    ctx.accept("UTF-8")                     # D35
    n = int(ctx.options.get("start", "1"))  # D18
    for doc in docs:                        # D8: all argument documents
        text = number(doc.text, n)
        ctx.replace(doc, text)              # D17
```

## 4. Open details

S1–S7 were settled on 2026-12-02 (D34–D40) and written into [spec.md](spec.md). What is still open
is listed in spec §13 and in its **[proposed]** sections.

## 5. Path to the first line of Rust

1. ~~Settle the blocking questions~~ (D1–D33), ~~the spec details~~ (D34–D40).
2. Reserve `larktools 0.0.0` on crates.io (D33): the placeholder crate is prepared; the owner publishes it.
3. ~~`git init`, `CLAUDE.md`, `README.md`, `docs/spec.md`~~.
4. ~~Acceptance scripts~~: `examples/.larktools/` (`number`, `align-tables`, `markdown.star`) with
   expected outputs, verified under marklark's Starlark interpreter.
5. ~~Cargo skeleton in marklark's shape~~: `src/lib.rs` + `src/main.rs`, `pyproject.toml`, `npm/`,
   `.github/workflows/release.yml`, licences, `RELEASING.md`, `INSTALL.md`.
6. Implement: lookup and config → Starlark runner, level 1, `ctx.replace`, apply/`--diff`/`--check`
   (the examples pass) → levels 2–3 → filter mode → `-i`/`-u` → MCP.
