# Installing larktools

Released on crates.io, PyPI, npm and GitHub Releases; what changed in each version is in
[docs/release-notes/](docs/release-notes/).

larktools is a single binary with no runtime dependencies. Pick whichever package manager you already
have; they all install the same program.

| You have | Install | Update | Uninstall |
|---|---|---|---|
| Python (uv) | `uv tool install larktools` | `uv tool upgrade larktools` | `uv tool uninstall larktools` |
| Python (pipx) | `pipx install larktools` | `pipx upgrade larktools` | `pipx uninstall larktools` |
| Python (pip) | `pip install larktools` | `pip install -U larktools` | `pip uninstall larktools` |
| Node.js | `npm install -g @verhas/larktools` | `npm update -g @verhas/larktools` | `npm uninstall -g @verhas/larktools` |
| Rust | `cargo install larktools` | `cargo install larktools` | `cargo uninstall larktools` |
| nothing | download a binary (below) | download again | delete the file |

Check the installation:

```sh
larktools --version
```

## Supported platforms

Prebuilt binaries (PyPI wheels, npm packages, GitHub Release archives):

| OS | Architectures |
|---|---|
| Linux | x86_64, aarch64 (static musl binaries; wheels for both glibc and musl) |
| macOS | Apple Silicon, Intel |
| Windows | x86_64 |

On anything else, `cargo install larktools` builds from source. It needs Rust 1.85 or later.

## Notes per channel

**PyPI.** The wheel contains the compiled binary and no Python code. It works with any Python 3.8 or
later, because Python is only the delivery vehicle. On macOS with Homebrew Python, or on Linux
distributions that protect the system Python, a global `pip install` is refused. Use `uv tool` or `pipx`,
or install into a virtualenv.

**npm.** The package is `@verhas/larktools` (npm refuses the plain name `larktools` as too similar to
an unrelated package); the command it installs is `larktools`. It depends on one small package per platform (`@verhas/larktools-darwin-arm64`, …).
npm installs only the one that matches your machine, and runs no install scripts. Do not install with
`--omit=optional` or `--no-optional`, because that skips the binary. You can run it once without
installing: `npx @verhas/larktools --version`.

**crates.io.** `cargo install` compiles the program, which takes a minute or two.

## Download a binary

From [GitHub Releases](https://github.com/verhas/larktools/releases/latest), take the archive for your
platform:

| Platform | Archive |
|---|---|
| Linux x86_64 | `larktools-<version>-x86_64-unknown-linux-musl.tar.gz` |
| Linux aarch64 | `larktools-<version>-aarch64-unknown-linux-musl.tar.gz` |
| macOS Apple Silicon | `larktools-<version>-aarch64-apple-darwin.tar.gz` |
| macOS Intel | `larktools-<version>-x86_64-apple-darwin.tar.gz` |
| Windows x86_64 | `larktools-<version>-x86_64-pc-windows-msvc.zip` |

Each archive has a `.sha256` file next to it. Verify, unpack, and put the binary on your `PATH`:

```sh
shasum -a 256 -c larktools-<version>-aarch64-apple-darwin.tar.gz.sha256
tar xzf larktools-<version>-aarch64-apple-darwin.tar.gz
mv larktools-<version>-aarch64-apple-darwin/larktools ~/.local/bin/
```

**macOS:** the binaries are signed with a Developer ID certificate and notarized by Apple, so they run
without a Gatekeeper prompt.

## From source

```sh
git clone https://github.com/verhas/larktools
cd larktools
cargo install --path .
```

## Use it from an agent

After installing, give Claude Code the commands as MCP tools. The access level you put in the
configuration is the most the agent gets (`-a1`: only the documents it names):

```sh
claude mcp add larktools -- larktools --mcp -a1
```

## Which copy is running?

When larktools is installed in more than one way, the first one on your `PATH` wins. To find it:

```sh
which -a larktools
```

After an uninstall, `hash -r` makes the shell forget a cached location.
