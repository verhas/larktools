# Examples and acceptance tests

- `.larktools/commands/number.star`: number headings across documents (`larktools number`).
- `.larktools/commands/align-tables.star`: align Markdown pipe tables (`larktools align-tables`).
- `.larktools/lib/markdown.star`: Markdown helpers in plain Starlark (headings, fences, tables).
- `.larktools/lib/stamp.star`: timestamps that move only when the content does (D54).
- `docs/`: input documents.
- `expected/<command>/`: the expected result of running `<command>` with default options on both
  documents in `docs/` together:

```sh
cd examples
larktools --diff number docs/01-intro.md docs/02-usage.md        # → expected/number/
larktools --diff align-tables docs/01-intro.md docs/02-usage.md  # → expected/align-tables/
```

The expected outputs were produced before the host existed, by running the scripts in marklark's
Starlark interpreter (the same `starlark-rust` version) with a stand-in `ctx`. The host's tests must
reproduce them, and running a command on its own expected output must change nothing.
