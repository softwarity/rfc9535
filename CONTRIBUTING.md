# Contributing

## Checks

```sh
git submodule update --init      # the JSONPath Compliance Test Suite, in tests/cts
cargo test --workspace           # unit tests, compliance suite, doctests
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps -p rfc9535
```

The compliance test suite is a git submodule pinned to a commit of
[jsonpath-compliance-test-suite](https://github.com/jsonpath-standard/jsonpath-compliance-test-suite);
`tests/compliance.rs` requires every one of its tests to pass, normalized
paths included. To move to a newer commit:

```sh
git -C tests/cts fetch && git -C tests/cts checkout <commit>
cargo test --test compliance -- --nocapture
```

Fuzzing needs a nightly toolchain and `cargo install cargo-fuzz`; the
corpus is seeded with the queries and documents of the compliance suite:

```sh
python3 fuzz/seed.py
cargo +nightly fuzz run compile_query -- -max_total_time=300
```

## Maintainers: releases

Releases are made by `.github/workflows/release.yml`, run by hand from the
**Actions** tab (**Release → Run workflow**, then pick `patch`, `minor` or
`major`). It runs the tests, then
[`softwarity/release-flow`](https://github.com/softwarity/release-flow):

1. the next version is computed from the highest `vX.Y.Z` tag and written
   into `Cargo.toml` (and `Cargo.lock`);
2. the `## NEXT RELEASE` section of `RELEASE_NOTES.md` becomes the
   version's section, and a fresh `## NEXT RELEASE` is opened;
3. the release commit and the tag are made on the runner, the crate is
   published to crates.io (skipped if that version is already there), and
   only then are the commit and the tag pushed and the GitHub Release
   created. A refused publish leaves nothing behind.

Write the notes of each change under `## NEXT RELEASE` in
`RELEASE_NOTES.md`, never under a version number: the workflow stamps it.

crates.io receives the crate through
[Trusted Publishing](https://crates.io/docs/trusted-publishing): no
crates.io token is stored in GitHub.

### One-time setup

1. On crates.io, in the crate's **Settings → Trusted Publishing**, add a
   GitHub publisher: owner `softwarity`, repository `rfc9535`, workflow
   `release.yml`, environment `release`. (Version 0.1.0 was published by
   hand: Trusted Publishing can only be configured on a crate that exists.)
2. On GitHub, in **Settings → Environments**, create the `release`
   environment, and add required reviewers if every publication must be
   approved.
3. The organization secret `PAT_TOKEN` must be available to the repository:
   the workflow pushes the release commit and the tag with it.
