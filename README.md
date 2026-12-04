# larktools

Run small, sandboxed [Starlark](https://github.com/bazelbuild/starlark) scripts that edit your text
documents.

```sh
larktools number docs/*.md          # number chapters across a book
larktools align-tables README.md    # align the columns of Markdown tables in the source
larktools --check align-tables *.md # in CI: fail if a table is not aligned
```

larktools has no document features of its own. Each command is a Starlark script in a `.larktools`
directory, yours (`~/.larktools`), your project's (`<project>/.larktools`), or installed from git
(`larktools -i <url>`; for Markdown, `larktools -i https://github.com/verhas/larktools-markdown`
gives `number` and `align-tables`). A script reads the documents it is given and, for each, proposes new content,
reports it checked, or reports it failed; larktools applies the proposals, atomically and only if the script succeeds, or
shows a diff (`--diff`).

```python
"""Upper-case every level-2 heading."""

def main(ctx, docs):
    ctx.accept("UTF-8")
    for doc in docs:
        lines = doc.lines
        for i in range(len(lines)):
            if lines[i].startswith("## "):
                lines[i] = lines[i].upper()
        doc.propose("\n".join(lines))
```

Scripts are sandboxed. By default (`-a1`) a script sees only the documents named on the command line.
`-a2` lets it read other files of the project, and `-a3` lets it list them. Secrets (`.env`, keys,
gitignored files) never exist for a script. Only the user grants a level, on the command line, never a
configuration file. Scripts write nothing themselves: larktools writes only the documents given.

larktools is the companion of [marklark](https://github.com/verhas/marklark), which keeps generated
parts of Markdown documents up to date. marklark never rewrites human-written text; larktools is for
exactly that.

**Status:** design complete ([docs/spec.md](docs/spec.md), [docs/decisions.md](docs/decisions.md));
running commands, packages (`-i`, `-u`), the MCP server (`--mcp`) and glob arguments on Windows work.
Install with `cargo install larktools`, `pip install larktools`, `npm install -g @verhas/larktools`, or
a binary from GitHub Releases ([INSTALL.md](INSTALL.md)).

License: MIT OR Apache-2.0.
