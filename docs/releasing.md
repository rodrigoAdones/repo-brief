# Releasing

A published version is permanent. `cargo yank` stops new projects from picking it, but nothing deletes it and its number cannot be reused.

## First version

crates.io requires the first version to be published by hand. After that, GitHub Actions publishes without a stored token.

1. Sign in to [crates.io](https://crates.io) with GitHub and verify your email in the account settings.
2. Create a [token](https://crates.io/settings/tokens) with the `publish-new` scope and a short expiration.
3. On an up-to-date `main` where CI passes, check that the date in `CHANGELOG.md` is today's. Then:

   ```sh
   cargo login
   cargo publish --dry-run --locked
   cargo publish --locked
   cargo logout
   ```

4. Revoke the token on crates.io.
5. In the settings of the crate, add a trusted publisher for GitHub: owner `rodrigoAdones`, repository `repo-brief`, workflow `release.yml`, environment `release`.
6. In the GitHub repository, open Settings > Environments, create `release`, add yourself as a required reviewer and allow only tags that match `v*`.
7. Tag the published commit. The workflow sees that the version is already on crates.io and only creates the GitHub release.

   ```sh
   git tag v0.1.0
   git push origin v0.1.0
   ```

8. Once a later version has been published by the workflow, turn on the crates.io setting that accepts only trusted publishing.

## Later versions

1. In a pull request, change `version` in `Cargo.toml`, run `cargo check` to update `Cargo.lock`, and move the `Unreleased` notes in `CHANGELOG.md` to a section with the version and date. Update the links at the end of the file, and the versions in the CI examples of `README.md`, such as `vX.Y.Z` and "after 0.5.0".
2. Merge it, then tag that commit on `main` with `v` and the version, and push the tag. Check the commit first: a pushed `v*` tag cannot be moved or deleted.
3. The workflow builds and runs the binaries for each system. If one fails, nothing is published.
4. Approve the `release` deployment on GitHub. The workflow tests, publishes to crates.io and creates the GitHub release with the binaries.

The binaries are built by `binaries.yml`, which also runs in pull requests that change it or the dependencies.

## If the workflow fails

Use **Re-run failed jobs** in GitHub Actions. It keeps the binaries already built, and skips crates.io if the version is there. The GitHub release stays a draft until it has every binary, because releases are immutable: once published, their files cannot change.

If the error is in the workflow itself, running it again does not help, because it uses the files of the tag. Fix it on `main` and release a new version.

## Choosing the version

What users depend on is the command line, its exit codes and the block markers. Before 1.0, raise the minor version for a new feature, a change that breaks any of them or a higher minimum Rust version. A version with only fixes raises the patch.

## If a version is broken

Publish a fixed version, then run `cargo yank --version <broken version>`. If a secret was published, revoke it first: yanking does not hide it.
