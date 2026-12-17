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

Releases are published to crates.io by `.github/workflows/release.yml` when
a `v*` tag is pushed, through
[Trusted Publishing](https://crates.io/docs/trusted-publishing): no token is
stored in GitHub. Trusted Publishing can only be configured on a crate that
already exists, so the first version is published by hand.

### One-time setup

1. Publish the first version by hand, from an up-to-date `main` whose
   `Cargo.toml` has that version, with a crates.io API token
   (`cargo login`):

   ```sh
   cargo publish -p rfc9535 --dry-run   # check the list of packaged files
   cargo publish -p rfc9535
   git tag v0.1.0 && git push origin v0.1.0
   ```

   The release workflow runs for that tag too, sees that the version is
   already on crates.io, and stops without publishing.
2. On crates.io, in the crate's **Settings → Trusted Publishing**, add a
   GitHub publisher: owner `softwarity`, repository `rfc9535`, workflow
   `release.yml`, environment `release`.
3. On GitHub, in **Settings → Environments**, create the `release`
   environment. Restrict it to tags matching `v*`, and add required
   reviewers if every publication must be approved.
4. Revoke the API token used for the first publish if it is no longer
   needed.

### Each release

1. Set the new version in `Cargo.toml`, and turn the `## Unreleased` section
   of `CHANGELOG.md` into `## X.Y.Z - YYYY-MM-DD`.
2. Commit, then tag and push: `git tag vX.Y.Z && git push origin vX.Y.Z`.
   The workflow checks that the tag matches `Cargo.toml`, runs the tests and
   publishes.
