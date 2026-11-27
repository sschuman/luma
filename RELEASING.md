# Releasing Luma

Luma's Rust package is named `luma-lang`; the installed executable is `luma`. The crates.io name `luma` belongs to a different project.

## Before tagging

1. Update `Cargo.toml` and `Cargo.lock` to the release version.
2. Finalize the matching `CHANGELOG.md` section and verify `LANGUAGE.md` describes the intended stable VM contract.
3. Run the formatting, Clippy, test, package, and publication dry-run checks listed in `README.md`.
4. Push the release commit to `master` and wait for the Linux, macOS, and Windows CI matrix to pass.
5. Add a crates.io API token as the repository Actions secret `CARGO_REGISTRY_TOKEN`. Do not commit the token or paste it into source files.

## Publish

Create and push an annotated version tag after the checks pass:

```sh
git tag -a v1.0.0 -m "Luma 1.0.0"
git push origin v1.0.0
```

The tag workflow builds host binaries and archives on Linux, macOS, and Windows, creates or updates the GitHub release, and publishes `luma-lang` to crates.io. The `CARGO_REGISTRY_TOKEN` secret is required for the crates.io job.

The standalone native-linker test and feature are experimental; the stable release contract applies to the bytecode VM.
