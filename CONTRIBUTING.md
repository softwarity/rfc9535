# Contributing

## Checks

```sh
git submodule update --init      # the JSONPath Compliance Test Suite, in tests/cts
cargo test --workspace --all-features   # unit tests, compliance suite, doctests, raw mode
cargo test -p rfc9535                   # without the raw feature
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo fmt --all --check
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps -p rfc9535 --all-features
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

Every green run of `.github/workflows/ci.yml` on `main` ends on the job
**Release (approve to publish)**. Approve it (**Review deployments**) to
release the tested commit: an empty comment is a `patch`, otherwise write
`minor` or `major`. A commit whose message contains `[skip release]` offers
no release. The job uses
[`softwarity/release-flow`](https://github.com/softwarity/release-flow):

1. the next version is computed from the highest `vX.Y.Z` tag and written
   into `Cargo.toml` (and `Cargo.lock`);
2. the `## NEXT RELEASE` section of `RELEASE_NOTES.md` becomes the
   version's section, and a fresh `## NEXT RELEASE` is opened;
3. the release commit and the tag are made on the runner, the crate is
   published to crates.io, and
   only then are the commit and the tag pushed and the GitHub Release
   created. A refused publish leaves nothing behind.

Write the notes of each change under `## NEXT RELEASE` in
`RELEASE_NOTES.md`, never under a version number: the workflow stamps it.

crates.io receives the crate through
[Trusted Publishing](https://crates.io/docs/trusted-publishing): the
workflow uses no stored crates.io token. Nothing is compiled in the job
that holds the push and publishing permissions: the tests and the
packaging check run in a job without secrets, and the crate is published
with `--no-verify`. Every action is pinned by commit; Dependabot keeps the
pins current.

### One-time setup

1. On crates.io, in the crate's **Settings → Trusted Publishing**, add a
   GitHub publisher: owner `softwarity`, repository `rfc9535`, workflow
   `ci.yml`, environment `release`. (Version 0.1.0 was published by
   hand: Trusted Publishing can only be configured on a crate that exists.)
2. On crates.io, in the crate's settings, enable **Trusted Publishing
   only**, so that no API token can publish the crate any more.
3. On GitHub, in **Settings → Environments**, create the `release`
   environment, restrict it to the `main` branch, and add a required
   reviewer so that every publication is approved.
4. The release App of the organization pushes the release commit and the
   tag; a ruleset lets nothing else create a `v*` tag.
