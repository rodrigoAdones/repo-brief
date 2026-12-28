use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use tempfile::TempDir;

const PACKAGE: &str = r#"{
    "name": "shop",
    "engines": {"node": ">=22"},
    "scripts": {"test": "vitest", "lint": "eslint ."},
    "devDependencies": {"vitest": "4"}
}"#;
const CI: &str = "on: pull_request\njobs:\n";

/// A repository without gaps, plus the given files, with its AGENTS.md generated.
fn repo(files: &[(&str, &str)]) -> TempDir {
    let dir = TempDir::new().unwrap();
    write(dir.path(), "package.json", PACKAGE);
    write(dir.path(), "package-lock.json", "{}");
    write(dir.path(), ".github/workflows/ci.yml", CI);
    write(dir.path(), "src/index.ts", "");
    write(dir.path(), "src/index.test.ts", "test('a', () => {});\n");
    for (path, text) in files {
        write(dir.path(), path, text);
    }
    let output = run(&[dir.path().to_str().unwrap()]);
    assert!(output.status.success(), "{output:?}");
    dir
}

fn write(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_repo-brief"))
        .args(args)
        .output()
        .unwrap()
}

/// Exit code and report.
fn check(root: &Path) -> (i32, String) {
    let output = run(&["check", root.to_str().unwrap()]);
    let report = String::from_utf8(output.stdout).unwrap();
    (output.status.code().unwrap(), report)
}

/// The report for a repository whose AGENTS.md ends with the given notes.
fn check_notes(files: &[(&str, &str)], notes: &str) -> (i32, String) {
    let dir = repo(files);
    let path = dir.path().join("AGENTS.md");
    let text = fs::read_to_string(&path).unwrap();
    fs::write(path, format!("{text}\n{notes}\n")).unwrap();
    check(dir.path())
}

#[test]
fn a_fresh_file_passes() {
    let dir = repo(&[]);
    assert_eq!(
        check(dir.path()),
        (0, "0 errors, 0 suggestions\nscore: 100/100\n".to_owned())
    );
}

#[test]
fn windows_line_endings_are_not_a_change() {
    let dir = repo(&[]);
    let path = dir.path().join("AGENTS.md");
    let text = fs::read_to_string(&path).unwrap();
    fs::write(path, text.replace('\n', "\r\n")).unwrap();
    assert_eq!(check(dir.path()).0, 0);
}

#[test]
fn an_outdated_block_fails_and_nothing_is_written() {
    let dir = repo(&[]);
    let before = fs::read_to_string(dir.path().join("AGENTS.md")).unwrap();
    write(
        dir.path(),
        "package.json",
        &PACKAGE.replace("\"test\"", "\"test:unit\""),
    );
    let (code, report) = check(dir.path());
    assert_eq!(code, 1);
    assert_eq!(
        report,
        "AGENTS.md: error: the generated block is out of date; run `repo-brief` to update it
    - - Test: `npm run test`
    + - Test: `npm run test:unit`
1 error, 0 suggestions
score: 90/100 (-10 outdated instructions)
"
    );
    let after = fs::read_to_string(dir.path().join("AGENTS.md")).unwrap();
    assert_eq!(before, after);
}

#[test]
fn a_missing_file_fails() {
    let dir = repo(&[]);
    fs::remove_file(dir.path().join("AGENTS.md")).unwrap();
    let (code, report) = check(dir.path());
    assert_eq!(code, 1);
    assert!(report.contains("AGENTS.md: error: the file does not exist"));
    assert!(!dir.path().join("AGENTS.md").exists());
}

#[test]
fn a_file_without_the_block_is_still_read() {
    let dir = repo(&[]);
    write(dir.path(), "AGENTS.md", "Start in `src/old.ts`.\n");
    let (code, report) = check(dir.path());
    assert_eq!(code, 1);
    assert!(report.contains("AGENTS.md:1: error: `src/old.ts` does not exist"));
    assert!(report.contains("suggestion: there is no generated block"));
}

#[test]
fn damaged_markers_cannot_be_checked() {
    let dir = repo(&[]);
    write(dir.path(), "AGENTS.md", "<!-- repo-brief:start -->\n");
    let output = run(&["check", dir.path().to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("markers"));
}

#[test]
fn mentions_of_things_that_do_not_exist_fail() {
    for (notes, problem) in [
        ("See `src/old.ts:12`.", "`src/old.ts` does not exist"),
        ("Look in `src/auth/`.", "`src/auth/` does not exist"),
        (
            "Read [the guide](docs/guide.md#top).",
            "`docs/guide.md` does not exist",
        ),
        ("[guide]: <docs/a%20b.md>", "`docs/a b.md` does not exist"),
        ("Run `npm run e2e`.", "no package.json defines `e2e`"),
        (
            "Run `CI=1 npm run test && npm run e2e`.",
            "no package.json defines `e2e`",
        ),
        (
            "```sh\n$ pnpm run e2e\n```",
            "no package.json defines `e2e`",
        ),
        (
            "Run `bash src/setup.sh --all`.",
            "`src/setup.sh` does not exist",
        ),
        ("Run `make deploy`.", "no Makefile defines `deploy`"),
    ] {
        let (code, report) = check_notes(&[], notes);
        assert!(
            report.contains(&format!("error: {problem}")),
            "{notes}: {report}"
        );
        assert_eq!(code, 1, "{notes}");
    }
}

#[test]
fn reports_the_line_in_the_file() {
    let dir = repo(&[]);
    let path = dir.path().join("AGENTS.md");
    let text = fs::read_to_string(&path).unwrap() + "\n`src/old.ts`\n";
    fs::write(path, &text).unwrap();
    let line = text.lines().count();
    let expected = format!("AGENTS.md:{line}: error: `src/old.ts`");
    assert!(check(dir.path()).1.contains(&expected));
}

#[test]
fn correct_and_unrelated_mentions_pass() {
    let files = [
        (".gitignore", "cache/\n"),
        ("apps/web/lib/api.ts", ""),
        ("apps/web/package.json", r#"{"scripts": {"dev": "x"}}"#),
        ("Makefile", "build test: deps\n"),
        ("a b.md", ""),
    ];
    for notes in [
        "`src/index.ts:3`, `src/`, `./src/index.ts` and [index](/src/index.ts)",
        "[spaces](a%20b.md), [site](https://example.com/a.md), [section](#rules)",
        "`lib/api.ts` is relative to a package",
        "`npm run dev`, `npm run test -- --run`, `make test` and `make -C other x`",
        "`src/cache/data.json`, `node_modules/x/index.js` and `dist/app.js` are generated",
        "Name branches `feat/login` or `fix/`; use `origin/main` and `application/json`",
        "`src/**/*.ts`, `src/<name>.ts`, `src/your-page/index.ts` and `/api/users.json`",
        "`@scope/pkg`, `~/.config/x.toml`, `example.com/x.html` and `../other/x.ts`",
        "<!-- `src/old.ts` -->",
        "```ts\nimport './old.ts'\nnpm run e2e\n```",
    ] {
        let (code, report) = check_notes(&files, notes);
        assert!(!report.contains("AGENTS.md:"), "{notes}: {report}");
        assert_eq!(code, 0, "{notes}");
    }
}

#[test]
fn doubtful_mentions_do_not_fail() {
    for notes in [
        "`legacy/`",
        "`lib/old.ts`",
        "`src/old`",
        "`yarn run eslint`",
    ] {
        let (code, report) = check_notes(&[], notes);
        assert!(report.contains("suggestion:"), "{notes}: {report}");
        assert_eq!(code, 0, "{notes}");
    }
}

#[test]
fn claude_file_is_checked_with_its_imports() {
    let dir = repo(&[]);
    write(
        dir.path(),
        "CLAUDE.md",
        "@AGENTS.md\n@docs/style.md\nWrite to @someone about @org/pkg.\n",
    );
    let (code, report) = check(dir.path());
    assert_eq!(code, 1);
    assert_eq!(
        report,
        "CLAUDE.md:2: error: `docs/style.md` does not exist\n1 error, 0 suggestions\n\
         score: 90/100 (-10 outdated instructions)\n"
    );

    write(dir.path(), "CLAUDE.md", "Be brief.\n");
    let (code, report) = check(dir.path());
    assert_eq!(code, 0);
    assert!(report.contains("CLAUDE.md: suggestion: it does not import AGENTS.md"));
}

#[test]
fn gaps_are_suggestions() {
    let dir = TempDir::new().unwrap();
    write(
        dir.path(),
        "package.json",
        r#"{"dependencies": {"next": "16"}}"#,
    );
    write(dir.path(), ".gitignore", ".env*\n");
    write(dir.path(), "app/page.ts", "fetch(process.env.API_URL)");
    run(&[dir.path().to_str().unwrap()]);
    let (code, report) = check(dir.path());
    assert_eq!(code, 0);
    for gap in [
        "no tests found; write some, and add a `test` script",
        "no linter found; add a `lint` script",
        "no CI found",
        "`package.json` has no lockfile",
        "`package.json` does not say which version",
        "`app/page.ts` reads the environment variable `API_URL`",
    ] {
        assert!(
            report.contains(&format!("suggestion: {gap}")),
            "{gap}: {report}"
        );
    }
    assert!(
        report.ends_with(
            "0 errors, 6 suggestions\nscore: 30/100 (-25 tests, -15 linter, -15 CI, -5 lockfile, \
             -5 language version, -5 .env.example)\n"
        ),
        "{report}"
    );
}

#[test]
fn finds_variables_that_the_example_does_not_mention() {
    let dir = repo(&[
        (".env.example", "API_URL=\n# API_KEY=\n"),
        (".env.development", "VITE_THEME=dark\n"),
        (
            "src/api.ts",
            "const key = process.env.API_KEY;\n\
             fetch(process.env.API_URL, process.env.PAY_KEY);\n\
             listen(process.env.PORT || 3000);\n\
             paint(import.meta.env.VITE_THEME);\n",
        ),
        ("src/api.test.ts", "test('a', () => process.env.TEST_KEY);"),
    ]);
    assert_eq!(
        check(dir.path()),
        (
            0,
            "suggestion: the code reads 1 environment variable that `.env.example` does not \
             mention; add the name, without secrets\n    PAY_KEY in src/api.ts:2\n\
             0 errors, 1 suggestion\nscore: 100/100\n"
                .to_owned()
        )
    );
}

#[test]
fn an_example_covers_only_its_directory() {
    let read = "f(process.env.PAY_KEY)";
    let (_, report) = check(
        repo(&[
            ("apps/web/.env.example", "API_URL=\n"),
            ("apps/web/pay.ts", read),
            ("apps/api/pay.ts", "f(process.env.DB_KEY)"),
        ])
        .path(),
    );
    assert!(
        report.contains("that `apps/web/.env.example` does not mention"),
        "{report}"
    );
    assert!(report.contains("PAY_KEY in apps/web/pay.ts:1"), "{report}");
    assert!(!report.contains("DB_KEY"), "{report}");

    // The example of a sample is not the one of the project.
    let (_, report) = check(
        repo(&[
            ("examples/a/.env.example", "API_URL=\n"),
            ("src/pay.ts", read),
        ])
        .path(),
    );
    assert!(!report.contains("PAY_KEY"), "{report}");
}

#[test]
fn a_new_laravel_config_is_not_reported() {
    let (_, report) = check(
        repo(&[
            (".env.example", "APP_KEY=\n"),
            (
                "config/services.php",
                "<?php return [env('AWS_URL'), env('PAY_KEY')];",
            ),
        ])
        .path(),
    );
    assert!(report.contains("reads 1 environment variable "), "{report}");
    assert!(report.contains("PAY_KEY in config/services.php:1"));
}

#[test]
fn finds_gaps_in_other_languages() {
    for (files, gaps) in [
        (
            vec![("requirements.txt", "flask>=3\n")],
            ["`requirements.txt` has no lockfile", "or `requires-python`"],
        ),
        (
            vec![("Cargo.toml", "[package]\nname = \"x\"\n")],
            ["commit `Cargo.lock`", "add `rust-version`"],
        ),
        (
            vec![("composer.json", r#"{"require": {"slim/slim": "4"}}"#)],
            ["commit `composer.lock`", "add `php` to `require`"],
        ),
    ] {
        let dir = TempDir::new().unwrap();
        for (path, text) in files {
            write(dir.path(), path, text);
        }
        let (_, report) = check(dir.path());
        for gap in gaps {
            assert!(report.contains(gap), "{gap}: {report}");
        }
    }
}

#[test]
fn packages_share_the_files_of_the_root() {
    let dir = repo(&[(
        "apps/web/package.json",
        r#"{"dependencies": {"next": "16"}}"#,
    )]);
    let (_, report) = check(dir.path());
    assert_eq!(report, "0 errors, 0 suggestions\nscore: 100/100\n");
}

#[test]
fn each_problem_costs_points_once() {
    let broken = "`src/a.ts`, `src/b.ts` and [c](c.md)";
    let (_, report) = check_notes(&[], broken);
    assert!(
        report.ends_with("3 errors, 0 suggestions\nscore: 90/100 (-10 outdated instructions)\n"),
        "{report}"
    );

    // A doubtful mention costs nothing.
    let (_, report) = check_notes(&[], "`legacy/`");
    assert!(report.ends_with("score: 100/100\n"), "{report}");

    let dir = repo(&[]);
    fs::remove_file(dir.path().join("AGENTS.md")).unwrap();
    let (_, report) = check(dir.path());
    assert!(
        report.ends_with("score: 80/100 (-20 AGENTS.md)\n"),
        "{report}"
    );
}

#[test]
fn tests_must_exist_and_not_only_their_command() {
    let cargo = "[package]\nname = \"x\"\n";
    let source = "#[cfg(test)]\nmod tests {\n    #[test]\n    fn a() {}\n}\n";
    for (files, message, loses) in [
        // `cargo test` always works.
        (
            vec![("Cargo.toml", cargo), ("src/lib.rs", "")],
            "suggestion: no tests found; write some, so",
            true,
        ),
        (
            vec![("Cargo.toml", cargo), ("src/lib.rs", source)],
            "",
            false,
        ),
        // A command without tests.
        (
            vec![("package.json", PACKAGE), ("a.js", "")],
            "suggestion: no tests found; write some, so",
            true,
        ),
        // Tests without a command.
        (
            vec![
                ("package.json", r#"{"scripts": {"lint": "eslint ."}}"#),
                ("a.test.js", "it('a', () => {})"),
            ],
            "suggestion: there are tests, but no command for them; add a `test` script",
            false,
        ),
        // The tests of other languages are not read, so the command decides.
        (
            vec![("Makefile", "test:\n\t./run\n"), ("main.c", "")],
            "",
            false,
        ),
        (
            vec![("Makefile", "build:\n\tcc main.c\n"), ("main.c", "")],
            "suggestion: no test command found",
            true,
        ),
    ] {
        let dir = TempDir::new().unwrap();
        for (path, text) in &files {
            write(dir.path(), path, text);
        }
        let (_, report) = check(dir.path());
        assert!(report.contains(message), "{files:?}: {report}");
        assert_eq!(report.contains("-25 tests"), loses, "{files:?}: {report}");
        if message.is_empty() {
            for problem in ["no tests", "no test command", "there are tests"] {
                assert!(!report.contains(problem), "{files:?}: {report}");
            }
        }
    }
}

#[test]
fn a_score_below_the_minimum_fails() {
    let dir = repo(&[
        (".gitignore", ".env\n"),
        ("src/api.ts", "fetch(process.env.API_URL)"),
    ]);
    let path = dir.path().to_str().unwrap();
    assert_eq!(run(&["check", path]).status.code(), Some(0));
    assert_eq!(
        run(&["check", path, "--min-score", "95"]).status.code(),
        Some(0)
    );
    let output = run(&["check", path, "--min-score", "96"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&output.stdout)
            .ends_with("score: 95/100 (-5 .env.example)\nthe score is below the minimum of 96\n")
    );
    assert_eq!(
        run(&["check", path, "--min-score", "101"]).status.code(),
        Some(2)
    );
}

#[test]
fn an_unknown_project_has_no_score() {
    let dir = TempDir::new().unwrap();
    write(dir.path(), "README.md", "");
    let path = dir.path().to_str().unwrap();
    run(&[path]);
    let (code, report) = check(dir.path());
    assert_eq!((code, report.contains("score")), (0, false), "{report}");
    let output = run(&["check", path, "--min-score", "50"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("there is no score"));
}

#[test]
fn a_directory_called_check_can_still_be_scanned() {
    let dir = TempDir::new().unwrap();
    write(dir.path(), "check/README.md", "");
    let output = Command::new(env!("CARGO_BIN_EXE_repo-brief"))
        .arg("./check")
        .current_dir(dir.path())
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert!(dir.path().join("check/AGENTS.md").exists());
}
