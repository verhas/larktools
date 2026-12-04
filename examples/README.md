# Examples and acceptance tests

The commands and the library are also published as a package,
[larktools-markdown](https://github.com/verhas/larktools-markdown): in a documentation project,
`larktools -i https://github.com/verhas/larktools-markdown` installs them.

- `.larktools/commands/number.star`: number headings across documents (`larktools number`).
- `.larktools/commands/align-tables.star`: align Markdown pipe tables (`larktools align-tables`).
- `.larktools/lib/markdown.star`: Markdown helpers in plain Starlark (headings, fences, tables, front
  matter, and `time_generated` reading the `generated` front-matter key, D64).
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
