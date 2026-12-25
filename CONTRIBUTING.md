# Contributing

Bug reports and suggestions are welcome as [issues](https://github.com/rodrigoAdones/repo-brief/issues/new/choose). For a vulnerability, follow the [security policy](SECURITY.md).

## Changing the code

For anything larger than a small fix, open an issue first to agree on the change. The [scope](docs/v1-scope.md) says what is left out for now.

1. Read the rules at the end of [AGENTS.md](AGENTS.md). They apply to people too.
2. Add a test to `tests/cli.rs`, or `tests/check.rs` for `check`, that fails without your change. Each test creates a small repository and checks the resulting file.
3. Run the checks that CI runs:

   ```sh
   cargo test
   cargo clippy --all-targets -- -D warnings
   cargo fmt --check
   cargo run -- check
   ```

4. Add a line under `Unreleased` in [CHANGELOG.md](CHANGELOG.md) if users will notice the change.
5. Open a pull request that says what changes and why.

Contributions are published under the [MIT license](LICENSE).
