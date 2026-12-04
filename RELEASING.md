# Releasing larktools

A release is one tag. `.github/workflows/release.yml` then checks, builds and publishes:

| Channel | What | Users install with |
|---|---|---|
| crates.io | the source | `cargo install larktools` |
| PyPI | one wheel per platform with the compiled binary inside (maturin, `bindings = "bin"`), plus the sdist | `pip install larktools` / `uv tool install larktools` |
| npm | `@verhas/larktools` plus one package per platform (`@verhas/larktools-linux-x64`, …) holding the binary | `npm install -g @verhas/larktools` / `npx @verhas/larktools` |
| GitHub Release | binary archives with SHA-256 checksums | download, or `cargo binstall larktools` |

Platforms: Linux x86_64 and aarch64 (manylinux and musllinux wheels, static musl binaries), macOS x86_64
and Apple Silicon, Windows x86_64.

## One-time setup

1. **crates.io.** The name was reserved with a placeholder `larktools 0.0.0`, published by hand.
   Create a token at https://crates.io/settings/tokens with the scope `publish-update`,
   limited to the crate `larktools`. In GitHub: Settings → Environments → create `crates-io`, add the
   secret `CARGO_REGISTRY_TOKEN` there. The token expires on 3 Dec 2027; renew it before then, or the
   crates.io job of the next tag fails (the other channels still publish).
2. **PyPI trusted publishing** (no token): at https://pypi.org/manage/account/publishing/ add a pending
   publisher — project `larktools`, owner `verhas`, repository `larktools`, workflow `release.yml`,
   environment `pypi`. In GitHub: Settings → Environments → create `pypi`. The environments
   have no reviewers and no branch rules, as in marklark.
3. **npm.**
   1. The npm account `verhas` (two-factor authentication on) is the one marklark uses. The main
      package is `@verhas/larktools`: npm refuses `larktools` as too similar to `lark-tools` (D75). The platform
      packages live in the user scope `@verhas/…`, as marklark's do, so no organisation is needed.
   2. **A new package's first version is published by hand**, from your terminal with 2FA: npm lets a
      token that bypasses 2FA only *stage* a first version (`E_STAGE_REQUIRED`), and trusted
      publishing can only be configured on a package that exists. Download the release binaries and
      publish:

      ```sh
      gh run download <run-id> -p 'binary-*' -D /tmp/larktools-npm && mkdir /tmp/larktools-npm/a && find /tmp/larktools-npm -type f -name 'larktools-*' -exec mv {} /tmp/larktools-npm/a/ \;
      node npm/build.mjs <version> /tmp/larktools-npm/a /tmp/larktools-npm/npm
      npm login
      for d in /tmp/larktools-npm/npm/*-*/ /tmp/larktools-npm/npm/larktools/; do (cd "$d" && npm publish --access public); done
      ```

      (platform packages first, `@verhas/larktools` last; its files are in `npm/out/larktools/`). This is needed again only if a platform is added.
   3. Then, for each of the six packages (`@verhas/larktools`, `@verhas/larktools-linux-x64`,
      `@verhas/larktools-linux-arm64`, `@verhas/larktools-darwin-x64`, `@verhas/larktools-darwin-arm64`,
      `@verhas/larktools-win32-x64`): npmjs.com → the package → Settings → Trusted Publisher → GitHub
      Actions: owner `verhas`, repository `larktools`, workflow `release.yml`, environment `npm`. From
      then on the workflow publishes without any token. Do not store an npm token in GitHub.

   The `npm` job builds the packages on every run; a manual run ends with `npm publish --dry-run`.
   Local check: `node npm/build.mjs <version> <dir with release archives> npm/out --partial`, then
   `npm pack` in `npm/out/*` and install the tarballs into a scratch project.

4. **macOS signing.** The `macos-sign` job signs the macOS binaries (in the archives and the wheels;
   npm reuses the archives) with a Developer ID certificate made only for this CI, with the hardened
   runtime and a secure timestamp, and notarizes them (`.github/scripts/macos-sign.sh`). GitHub
   environment `apple` (no reviewer, no branch rule, as in marklark) holds: `APPLE_CERT_P12` (base64 `.p12` of that
   certificate and its key, key named `larktools CI`), `APPLE_CERT_PASSWORD`, `APPLE_CERT_SHA1` (the
   certificate is chosen by hash: the name has an accented letter), `APPLE_API_KEY_P8` (base64 App
   Store Connect API key, role Developer), `APPLE_API_KEY_ID`, `APPLE_API_ISSUER_ID`. Without the
   secrets a manual run stays unsigned with a warning; a tag fails. If the key leaks, revoke that one
   certificate (it signs only larktools) and the API key. This is a separate certificate from
   marklark's (D33); it expires on 2 Jan 2028.
   Local test (login keychain, no notarization):
   `APPLE_CERT_SHA1=<hash> NOTARIZE=0 .github/scripts/macos-sign.sh <archives-dir> <wheels-dir>`.

## Each release

Every release is public: a version on crates.io or PyPI can never be reused, not even after a yank
or a deletion, so there is no practice release.

```sh
cd ~/github/larktools
git pull

# 1. Release notes: they become the text of the GitHub Release; a tag without them fails.
$EDITOR docs/release-notes/X.Y.Z.md
git add docs/release-notes/X.Y.Z.md
git commit -m "Release notes for X.Y.Z"
git push

# 2. Optional dry run: builds, signs and smoke-tests on every OS, publishes nothing (~25 min).
#    Also: Actions → release → Run workflow.
./build.sh dry-run

# 3. The release (~30 min).
./build.sh release X.Y.Z

# 4. A few minutes later, when the registries have caught up (npm is the slowest).
./build.sh status X.Y.Z
```

The notes file follows the earlier ones in `docs/release-notes/`: a title, the date, then sections
such as *Fixed*, *Changed*, *Release process*. Use absolute links (`https://github.com/verhas/larktools/blob/main/…`):
the file is also shown on the GitHub Release page, where relative links break.

`./build.sh release X.Y.Z` does, in order:

1. Checks that you are on `main` with no local changes and nothing unpushed, that
   `docs/release-notes/X.Y.Z.md` exists, and that `X.Y.Z` is newer than the current version and not
   tagged yet.
2. Sets `version = "X.Y.Z"` in `Cargo.toml` and updates `Cargo.lock`.
3. Runs the tests, clippy, a release build and the smoke test on this machine.
4. Commits "Release X.Y.Z", pushes, tags `vX.Y.Z` and pushes the tag.
5. Waits for the release workflow and prints each job's result; it exits with 1 if a job failed.
6. Shows what crates.io, PyPI, npm and GitHub Releases have.

The workflow refuses a tag that does not match the `Cargo.toml` version. Its `smoke` job installs the
archive, the wheel and the npm packages on Linux x86_64 and aarch64, macOS Apple Silicon and Intel,
and Windows, and runs them on the examples (`.github/scripts/smoke.sh`, also `./build.sh smoke`
locally); nothing is published unless all pass. Intel macOS runs on `macos-15-intel`, GitHub's last
Intel image (until about fall 2027); after that, smoke-test the x86_64 binary under Rosetta 2 on
`macos-latest`.

### When something fails

- **Before the tag is pushed** (steps 1–3 of `build.sh release`): nothing is published. Fix the
  problem, `git checkout Cargo.toml Cargo.lock`, and run `./build.sh release X.Y.Z` again.
- **In the workflow, before publishing** (tests, builds, signing, smoke tests): nothing is out. Fix
  the problem and release the next patch version; the tag `vX.Y.Z` stays as a record of the attempt.
- **In a publishing job only** (`crates`, `pypi`, `npm`, `github-release`): fix the cause (a token, a
  trusted-publisher setting) and click *Re-run failed jobs* on the run, or
  `gh run rerun <run-id> --failed -R verhas/larktools`. The npm job skips the packages that are
  already published, so a rerun is safe.

## Checked locally

`cargo package --list` (the crate contents), `maturin build` (a wheel for the local platform, installed
into a fresh virtualenv and run), `maturin sdist`, and `actionlint` on the workflow. Cross-platform builds
only run on GitHub; use the dry run.

The repository is public, so the workflow's Actions minutes are free.
