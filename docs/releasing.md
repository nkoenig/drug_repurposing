# Releasing

A release is a tag on `main`. Pushing the tag is the whole act: GitHub runs
CI on the tagged commit, builds the archives and publishes the release.
Nothing is published unless every step before it passed (`D-085`).

## Version numbers

One number for the whole workspace, in `[workspace.package]` of the root
`Cargo.toml`. It follows [semantic versioning](https://semver.org):

| Change | Before 1.0.0 | From 1.0.0 |
|---|---|---|
| Breaks a command, flag, case or input file, or the run store | middle number (`0.2.0` → `0.3.0`) | first number |
| Adds a feature | middle or last | middle number |
| Fixes a bug | last number (`0.2.0` → `0.2.1`) | last number |

A tag is `v` plus the version: `v0.2.0`. A release candidate is
`v0.2.0-rc.1`; it is checked against, and takes its notes from, version
`0.2.0`, and is published marked "pre-release".

## The changelog

`CHANGELOG.md` is written by hand, in plain language, for the people who use
the tools. Every pull request that changes what a user sees adds a line under
`## [Unreleased]`. The `Changelog` check fails a pull request that does not
touch the file, unless it carries the `skip-changelog` label (a refactor, a
test, a CI change); adding the label re-runs the check. Dependabot's pull
requests are exempt.

## Cutting a release

1. Open a pull request that:
   - sets `version` in the root `Cargo.toml` and runs `cargo check` so
     `Cargo.lock` follows;
   - renames `## [Unreleased]` in `CHANGELOG.md` to `## [X.Y.Z] - YYYY-MM-DD`,
     adds a new empty `## [Unreleased]` above it, and updates the two link
     lines at the foot.
2. Check the notes read as intended: `packaging/release-notes.sh vX.Y.Z`.
3. Merge it. Wait for CI on `main` to pass.
4. Tag **that merge commit by its hash** and push the tag. Not "whatever is
   on `main` now": a pull request merged in between would ship in the
   programs while its changelog line sat under Unreleased.

   ```
   git fetch origin
   git tag -a vX.Y.Z <merge commit> -m "vX.Y.Z"
   git push origin vX.Y.Z
   ```

### A release candidate first

To try the programs before the release, push `vX.Y.Z-rc.1` at step 4. It
needs no change to `Cargo.toml` or the changelog, and is published marked
"pre-release". Its programs report `X.Y.Z-rc.1` as their version, in
`dr --version`, the console's title and every run they record.

If the candidate shows a fault, fix it in a pull request that adds its
changelog line **under the dated `## [X.Y.Z]` section**, not under
Unreleased, and corrects that section's date if the day has changed. Then
push `vX.Y.Z-rc.2` on that merge commit. Tag `vX.Y.Z` on the commit of the
last good candidate.

### Who can release

Anyone who can push a tag to the repository. GitHub can restrict that with a
tag ruleset on `v*`; none is set.

## What the tag sets off

`.github/workflows/release.yml`, in order; each step runs only if the one
before it passed.

1. **Check.** The tag is a commit on `main`, names the version in
   `Cargo.toml`, and `CHANGELOG.md` has a non-empty section for it.
2. **CI.** Every job in `ci.yml`, against the tagged commit: format, lint,
   tests, coverage, the Windows build and tests, the pre-commit hooks.
3. **Draft.** A draft release with that changelog section as its notes.
4. **Build.** `dr` and `dr-console` built in release mode with `--locked` on
   Ubuntu 24.04 and Windows, packed with the install script, `README.txt`
   and `CHANGELOG.md`. The packed `dr` must run and report exactly the
   tag's version.
5. **Publish.** `SHA256SUMS` is added and the release goes public to
   everyone with access to the repository.

Each release offers:

- `drug-repurposing-X.Y.Z-linux-x86_64.tar.gz`
- `drug-repurposing-X.Y.Z-windows-x86_64.zip`
- `SHA256SUMS`

## When it fails

A failure before step 5 leaves a draft, or nothing. Fix the cause on `main`.

- **If the fix needs no new commit** (a runner fault): re-run the failed
  jobs from the Actions page. The draft and its uploads are reused.
- **If it needs a commit:** delete the tag and the draft, then tag the new
  commit. Do this only while the release is still a draft.

  ```
  gh release delete vX.Y.Z --yes
  git push origin :refs/tags/vX.Y.Z && git tag -d vX.Y.Z
  ```

A published release is never rebuilt or re-tagged: the workflow refuses.
Fix it with a new version.

## Not done

- The Windows programs are not code-signed, so Windows warns on first run.
- The archives do not hold `pdftotext`, llama.cpp or a model tool;
  `packaging/README.txt` lists what each feature needs. Structure comparison
  needs nothing: it is compiled in (`D-090`).
- Linux on ARM and macOS are not built.
