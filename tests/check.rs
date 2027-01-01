use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use serde_json::{Value, json};
use tempfile::TempDir;

const PACKAGE: &str = r#"{
    "name": "shop",
    "engines": {"node": ">=22"},
    "scripts": {"test": "vitest", "lint": "eslint ."},
    "devDependencies": {"vitest": "4"}
}"#;
const CI: &str = "on: pull_request
jobs:
  a:
    steps:
      - run: npm test
      - run: npm run lint
";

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
score: 90/100 (-10 errors in the instructions)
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
fn text_can_say_that_something_is_gone() {
    for notes in [
        "Middleware is no longer registered in `src/Kernel.ts`.",
        "`src/old.ts` does not exist anymore; use `src/index.ts`.",
    ] {
        let (code, report) = check_notes(&[], notes);
        assert_eq!(code, 0, "{notes}: {report}");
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
         score: 90/100 (-10 errors in the instructions)\n"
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
fn reads_an_example_that_gitignore_covers() {
    let (_, report) = check(
        repo(&[
            (".gitignore", ".env*\n"),
            (".env.example", "API_URL=\n"),
            ("src/pay.ts", "f(process.env.API_URL, process.env.PAY_KEY)"),
        ])
        .path(),
    );
    assert!(report.contains("reads 1 environment variable "), "{report}");
    assert!(report.contains("PAY_KEY in src/pay.ts:1"), "{report}");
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
        report
            .ends_with("3 errors, 0 suggestions\nscore: 90/100 (-10 errors in the instructions)\n"),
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

/// The report for a repository that has only these files.
fn check_files(files: &[(&str, &str)]) -> String {
    let dir = TempDir::new().unwrap();
    for (path, text) in files {
        write(dir.path(), path, text);
    }
    check(dir.path()).1
}

/// The line of the report with the score.
fn score(files: &[(&str, &str)]) -> String {
    let report = check_files(files);
    let line = report.lines().find(|line| line.starts_with("score: "));
    line.unwrap().to_owned()
}

#[test]
fn says_what_the_score_could_not_measure() {
    let makefile = ("Makefile", "test:\n\t./run\n");
    let pom = ("pom.xml", "<project/>");
    let java = ("src/test/java/ATest.java", "@Test\nvoid a() {}\n");
    let cases: &[(&[(&str, &str)], &str)] = &[
        (&[makefile, ("main.cpp", "")], "tests (C++), linter (C++)"),
        (
            &[makefile, ("main.cpp", ""), ("a.h", ""), ("run.sh", "")],
            "tests (C, C++), linter (C)",
        ),
        // Only the part that cannot be read is in doubt.
        (
            &[makefile, ("main.cpp", ""), ("a_test.go", "func TestA(")],
            "linter (C++)",
        ),
        (
            &[
                ("Makefile", "test:\n\t./run\nlint:\n\t./lint\n"),
                ("main.cpp", ""),
            ],
            "tests (C++)",
        ),
        // No command costs the points, so nothing about the tests is taken for granted.
        (
            &[("Makefile", "build:\n\tcc main.c\n"), ("main.c", "")],
            "linter (C)",
        ),
        (&[makefile], "tests, linter"),
        (&[makefile, ("run.sh", "")], "tests (Shell), linter (Shell)"),
        (&[pom, java], "linter (Java), language version (Java)"),
        (
            &[
                makefile,
                ("Gemfile", ""),
                ("a.rb", ""),
                ("test/a_test.rb", "def test_a\n"),
                (".gitignore", ".env\n"),
            ],
            "linter (Ruby), lockfile (Ruby), language version (Ruby), .env.example (Ruby)",
        ),
        (
            &[("setup.py", ""), ("pyproject.toml", "[tool.ruff]\n")],
            "lockfile (Python), language version (Python)",
        ),
    ];
    for (files, expected) in cases {
        let report = check_files(files);
        let line = report.lines().last().unwrap();
        assert_eq!(line, format!("not measured: {expected}"), "{files:?}");
    }
}

#[test]
fn what_is_measured_or_does_not_apply_is_not_listed() {
    let cases: &[&[(&str, &str)]] = &[
        &[
            ("package.json", PACKAGE),
            ("a.test.js", "it('a', () => {})"),
        ],
        &[
            ("package.json", "{\"scripts\": {\"a\": \"b\"}}"),
            ("a.js", ""),
        ],
        &[
            ("Cargo.toml", "[package]\nname = \"x\"\n"),
            ("src/lib.rs", ""),
        ],
        &[("composer.json", "{}"), ("a.php", ""), ("psalm.xml", "")],
        &[("requirements.txt", "flask\n"), ("setup.py", "")],
        &[("go.mod", "module x\n"), ("main.go", "")],
    ];
    for files in cases {
        let report = check_files(files);
        assert!(!report.contains("not measured"), "{files:?}: {report}");
    }
}

#[test]
fn many_scripts_do_not_hide_the_linter() {
    let mut scripts: Vec<_> = (0..20).map(|n| format!(r#""test:{n}": "x""#)).collect();
    scripts.push(r#""lint": "eslint .""#.to_owned());
    let package = format!(r#"{{"scripts": {{{}}}}}"#, scripts.join(","));
    let score = score(&[("package.json", &package), ("a.js", "")]);
    assert!(!score.contains("linter"), "{score}");
}

#[test]
fn recognizes_linters_without_a_lint_script() {
    for files in [
        [
            ("package.json", r#"{"scripts": {"js-lint": "x"}}"#),
            ("a.js", ""),
        ],
        [("package.json", "{}"), (".eslintrc.json", "{}")],
        [("composer.json", "{}"), ("phpstan.neon.dist", "")],
        [("composer.json", "{}"), ("psalm.xml", "")],
    ] {
        let score = score(&files);
        assert!(!score.contains("linter"), "{files:?}: {score}");
    }
    let score = score(&[("composer.json", "{}"), ("a.php", "")]);
    assert!(score.contains("-15 linter"), "{score}");
}

#[test]
fn a_few_files_in_another_language_cost_nothing() {
    let package = ("e2e/package.json", r#"{"devDependencies": {"x": "1"}}"#);
    let java: Vec<_> = (0..40).map(|n| format!("src/A{n}.java")).collect();
    let mut files = vec![package, ("pom.xml", ""), ("e2e/a.js", "")];
    files.extend(java.iter().map(|path| (path.as_str(), "")));
    assert_eq!(
        score(&files),
        "score: 40/100 (-25 tests, -20 AGENTS.md, -15 CI)"
    );

    // With more JavaScript its own gaps count, but the linters of Java are still unknown.
    let scripts: Vec<_> = (0..10).map(|n| format!("e2e/{n}.js")).collect();
    files.extend(scripts.iter().map(|path| (path.as_str(), "")));
    assert_eq!(
        score(&files),
        "score: 30/100 (-25 tests, -20 AGENTS.md, -15 CI, -5 lockfile, -5 language version)"
    );
}

#[test]
fn libraries_can_ignore_their_lockfile() {
    let library = r#"{"files": ["lib"], "dependencies": {"x": "1"}}"#;
    let application = r#"{"dependencies": {"x": "1"}}"#;
    let composer = r#"{"require": {"slim/slim": "4"}}"#;
    let node = (".gitignore", "package-lock.json\n");
    let php = (".gitignore", "composer.lock\n");
    for (files, costs) in [
        (vec![("package.json", library), node], false),
        (vec![("package.json", library)], true),
        (vec![("package.json", application), node], true),
        (vec![("composer.json", composer), php], false),
        (vec![("composer.json", composer)], true),
    ] {
        let score = score(&files);
        assert_eq!(score.contains("lockfile"), costs, "{files:?}: {score}");
    }
}

#[test]
fn finds_ci_of_other_services() {
    for path in [
        ".forgejo/workflows/test.yml",
        ".gitea/workflows/test.yaml",
        ".travis.yml",
        "appveyor.yml",
        "azure-pipelines.yml",
        "Jenkinsfile",
    ] {
        let score = score(&[("composer.json", "{}"), (path, "on: pull_request\n")]);
        assert!(!score.contains("-15 CI"), "{path}: {score}");
    }
}

const DEPLOY: &str = "on:
  push:
    branches: [main]
jobs:
  deploy:
    steps:
      - uses: actions/checkout@v6
      - run: npm ci
      - run: npx wrangler deploy
";

#[test]
fn ci_must_run_the_checks_on_pull_requests() {
    let dir = repo(&[(".github/workflows/ci.yml", DEPLOY)]);
    assert_eq!(
        check(dir.path()),
        (
            0,
            "suggestion: CI does not run the tests or the linter on pull requests; add \
             `npm run test` and `npm run lint`\n0 errors, 1 suggestion\nscore: 100/100\n"
                .to_owned()
        )
    );
}

#[test]
fn says_which_check_ci_leaves_out() {
    let on_pull_request = |steps: &str| format!("on: pull_request\njobs:\n  a:\n{steps}");
    let lint = on_pull_request("    steps:\n      - run: npm run lint\n");
    let script = on_pull_request("    steps:\n      - run: ./build.sh\n");
    let make = on_pull_request("    steps:\n      - run: make verify\n");
    let external = on_pull_request("    uses: org/repo/.github/workflows/ci.yml@v1\n");
    let local = on_pull_request("    uses: ./.github/workflows/checks.yml\n");
    let action = on_pull_request("    steps:\n      - uses: org/test-everything@v1\n");
    let ci = ".github/workflows/ci.yml";
    let gitlab = "deploy:\n  script: [npm ci, npx wrangler deploy]\n";
    let circleci = "jobs:\n  a:\n    steps:\n      - checkout\n      - run: npm test\n";
    for (files, missing) in [
        (vec![(ci, lint.as_str())], "the tests on"),
        (
            vec![(ci, DEPLOY), (".gitlab-ci.yml", gitlab)],
            "the tests or the linter on",
        ),
        (
            vec![(ci, DEPLOY), (".circleci/config.yml", circleci)],
            "the linter on",
        ),
        (vec![(ci, script.as_str())], ""),
        (
            vec![
                (ci, make.as_str()),
                (
                    "Makefile",
                    "verify: unit\n\tnpx eslint .\nunit:\n\tnpx vitest run\n",
                ),
            ],
            "",
        ),
        (vec![(ci, external.as_str())], ""),
        (vec![(ci, action.as_str())], ""),
        (
            vec![
                (ci, local.as_str()),
                (
                    ".github/workflows/checks.yml",
                    "on: workflow_call\njobs:\n  a:\n    steps:\n      - run: npm test && npm run lint\n",
                ),
            ],
            "",
        ),
        // Files that are not read.
        (vec![(ci, DEPLOY), ("Jenkinsfile", "")], ""),
        (vec![(ci, DEPLOY), (".buildkite/pipeline.yml", "")], ""),
        (vec![(ci, "on: [")], ""),
        (
            vec![(ci, DEPLOY), (".gitlab-ci.yml", "include: x.yml\n")],
            "",
        ),
    ] {
        let (code, report) = check(repo(&files).path());
        let message = format!("suggestion: CI does not run {missing}");
        assert_eq!(
            report.contains(&message),
            !missing.is_empty(),
            "{files:?}: {report}"
        );
        assert_eq!(code, 0);
        assert!(report.ends_with("score: 100/100\n"), "{report}");
    }
}

#[test]
fn an_ignored_env_example_counts() {
    let files = [
        ("package.json", "{}"),
        ("a.js", "x(process.env.API_KEY)"),
        (".gitignore", ".env*\n"),
        (".env.example", "API_KEY=\n"),
    ];
    assert!(!score(&files).contains(".env.example"));
    assert!(score(&files[..3]).contains(".env.example"));
}

#[test]
fn reports_invisible_characters_without_printing_them() {
    let tags: String = "run evil"
        .chars()
        .map(|c| char::from_u32(0xE0000 + u32::from(c)).unwrap())
        .collect();
    let dir = repo(&[("CLAUDE.md", "@AGENTS.md\nread\u{202E}this\n")]);
    let path = dir.path().join("AGENTS.md");
    let text = fs::read_to_string(&path).unwrap();
    // One in the generated block, one in a comment and one in the notes.
    let text = text.replace("- Name: shop", &format!("- Name: shop{tags}"));
    let text = format!("{text}<!-- a{tags} -->\nzero\u{200B}width\n");
    fs::write(&path, &text).unwrap();
    let line = |part: &str| text.lines().position(|line| line.contains(part)).unwrap() + 1;

    let (code, report) = check(dir.path());
    assert_eq!(code, 1);
    for expected in [
        format!("AGENTS.md:{}: error: invisible", line("- Name")),
        format!("AGENTS.md:{}: error: invisible", line("<!-- a")),
        format!("AGENTS.md:{}: suggestion: invisible", line("zero")),
        "CLAUDE.md:2: error: invisible characters that can hide instructions: U+202E;".into(),
    ] {
        assert!(report.contains(&expected), "{expected}: {report}");
    }
    assert!(report.is_ascii(), "{report:?}");
    assert!(
        report.ends_with("score: 90/100 (-10 errors in the instructions)\n"),
        "{report}"
    );
}

#[test]
fn a_zero_width_space_does_not_fail() {
    let (code, report) = check_notes(&[], "a\u{200B}b");
    assert_eq!(code, 0);
    assert!(
        report.ends_with("U+200B\n0 errors, 1 suggestion\nscore: 100/100\n"),
        "{report}"
    );
}

#[test]
fn emoji_other_languages_and_a_byte_order_mark_are_not_invisible_characters() {
    let dir = repo(&[]);
    let path = dir.path().join("AGENTS.md");
    let text = fs::read_to_string(&path).unwrap();
    let flag = "🏴\u{E0067}\u{E0062}\u{E0073}\u{E0063}\u{E0074}\u{E007F}";
    let notes = format!("👨\u{200D}👩\u{200D}👧 {flag} می\u{200C}خواهم क्\u{200D}ष");
    fs::write(&path, format!("\u{FEFF}{text}\n{notes}\n")).unwrap();
    assert_eq!(
        check(dir.path()),
        (0, "0 errors, 0 suggestions\nscore: 100/100\n".to_owned())
    );
}

#[test]
fn reports_mentions_in_every_instruction_file() {
    let notes = "# Rules\n\nStart in `src/gone.ts`.\nRun `pnpm run nope`.\n";
    let places = [
        "packages/x/AGENTS.md",
        "packages/x/CLAUDE.md",
        ".claude/CLAUDE.md",
        "GEMINI.md",
        ".cursorrules",
        ".cursor/rules/a.mdc",
        ".github/copilot-instructions.md",
    ];
    let dir = repo(&places.map(|place| (place, notes)));
    let (code, report) = check(dir.path());
    assert_eq!(code, 1);
    for place in places {
        for expected in [
            format!("{place}:3: error: `src/gone.ts` does not exist\n"),
            format!("{place}:4: error: no package.json defines `nope`\n"),
        ] {
            assert!(report.contains(&expected), "{expected}: {report}");
        }
    }
    assert!(
        report.ends_with("score: 90/100 (-10 errors in the instructions)\n"),
        "{report}"
    );
}

#[test]
fn ignored_and_sample_instruction_files_are_not_read() {
    let notes = "Start in `src/gone.ts`.\n";
    let dir = repo(&[
        (".gitignore", "GEMINI.md\n/local/\n"),
        ("GEMINI.md", notes),
        ("local/AGENTS.md", notes),
        ("templates/app/AGENTS.md", notes),
        ("node_modules/x/AGENTS.md", notes),
    ]);
    assert_eq!(check(dir.path()).0, 0);
}

#[test]
fn mentions_can_be_relative_to_the_instruction_file() {
    let dir = repo(&[
        ("packages/x/package.json", r#"{"scripts": {"e2e": "x"}}"#),
        ("packages/x/docs/guide.md", ""),
        ("packages/y/lib/a.ts", ""),
        (
            "packages/x/AGENTS.md",
            "[guide](docs/guide.md), [y](../y/lib/a.ts), [root](src/index.ts), `../y/lib/a.ts`
`npm run e2e` is here and `npm run lint` in the root
[page](/guides/start) and [from the site](/docs/guide.md), `docs/vYYYY_MM_DD.md`
",
        ),
        ("packages/x/CLAUDE.md", "@AGENTS.md and @docs/guide.md\n"),
        (
            ".cursor/rules/a.mdc",
            "[index](mdc:src/index.ts) and `npm run e2e`\n",
        ),
        (
            ".github/copilot-instructions.md",
            "[ci](workflows/ci.yml) and [index](../src/index.ts)\n",
        ),
    ]);
    assert_eq!(
        check(dir.path()),
        (0, "0 errors, 0 suggestions\nscore: 100/100\n".to_owned())
    );
}

#[test]
fn broken_mentions_relative_to_the_instruction_file_fail() {
    for (file, text, problem) in [
        (
            "packages/x/AGENTS.md",
            "[a](docs/a.md)",
            "`packages/x/docs/a.md` does not exist",
        ),
        (
            "packages/x/AGENTS.md",
            "`../y/a.ts`",
            "`packages/y/a.ts` does not exist",
        ),
        // Claude Code reads an import only from the directory of the file.
        (
            "packages/x/CLAUDE.md",
            "@src/index.ts",
            "`packages/x/src/index.ts` does not exist",
        ),
        ("GEMINI.md", "@docs/a.md", "`docs/a.md` does not exist"),
        (
            ".cursor/rules/a.mdc",
            "[a](mdc:src/a.ts)",
            "`src/a.ts` does not exist",
        ),
    ] {
        let (code, report) = check(repo(&[(file, text)]).path());
        let expected = format!("{file}:1: error: {problem}");
        assert!(report.contains(&expected), "{expected}: {report}");
        assert_eq!(code, 1, "{file}");
    }
}

#[test]
fn a_script_of_an_unrelated_package_is_a_suggestion() {
    let dir = repo(&[
        ("packages/x/AGENTS.md", "Run `npm run e2e`.\n"),
        ("packages/y/package.json", r#"{"scripts": {"e2e": "x"}}"#),
    ]);
    let (code, report) = check(dir.path());
    assert_eq!(code, 0, "{report}");
    let expected = "packages/x/AGENTS.md:1: suggestion: only the package.json of another \
                    directory defines `e2e`";
    assert!(report.contains(expected), "{report}");
}

#[test]
fn reports_invisible_characters_in_every_instruction_file() {
    let dir = repo(&[(".cursorrules", "read\u{202E}this\n")]);
    let (code, report) = check(dir.path());
    assert_eq!(code, 1);
    assert!(
        report.contains(".cursorrules:1: error: invisible"),
        "{report}"
    );
}

/// Exit code, output and errors of `check --format github`.
fn check_github(root: &Path, options: &[&str]) -> (i32, String, String) {
    let mut args = vec!["check", root.to_str().unwrap(), "--format", "github"];
    args.extend(options);
    let output = run(&args);
    (
        output.status.code().unwrap(),
        String::from_utf8(output.stdout).unwrap(),
        String::from_utf8(output.stderr).unwrap(),
    )
}

#[test]
fn github_shows_findings_on_their_line() {
    let dir = repo(&[]);
    write(dir.path(), "CLAUDE.md", "@AGENTS.md\n\nSee `src/old.ts`.\n");
    write(dir.path(), "packages/x/AGENTS.md", "`src/old.ts`\n");
    fs::remove_file(dir.path().join("package-lock.json")).unwrap();
    let (code, report, _) = check_github(dir.path(), &["--min-score", "90"]);
    assert_eq!(code, 1);
    let lines: Vec<_> = report.lines().collect();
    assert!(lines.contains(&"::error file=CLAUDE.md,line=3::`src/old.ts` does not exist"));
    assert!(
        lines.contains(&"::error file=packages/x/AGENTS.md,line=1::`src/old.ts` does not exist")
    );
    assert!(lines.iter().any(|line| line.starts_with("::notice::")));
    assert_eq!(
        lines.last(),
        Some(&"::error::the score is below the minimum of 90")
    );
}

#[test]
fn github_paths_start_at_the_git_repository() {
    let dir = repo(&[]);
    write(dir.path(), "a, b/web/CLAUDE.md", "[a](old.md)\n");
    fs::create_dir(dir.path().join(".git")).unwrap();
    let (_, report, _) = check_github(&dir.path().join("a, b/web"), &[]);
    assert!(
        report.contains("::error file=a%2C b/web/CLAUDE.md,line=1::`old.md` does not exist\n"),
        "{report}"
    );
}

#[test]
fn github_gets_no_commands_from_the_repository() {
    let dir = repo(&[]);
    let path = dir.path().join("AGENTS.md");
    let text = fs::read_to_string(&path).unwrap();
    // A link decodes `%0A`, and a change of the block is copied to the report.
    let text = text.replace("- Test:", "::stop-commands::x 100%0A::error::y\n- Test:");
    let links = "[a](b%0A::stop-commands::x.md) [a](%25/b.md) [a](b%0Ac.md)";
    fs::write(&path, format!("{text}\n{links}\n")).unwrap();
    // The name of a file that cannot be read reaches the warnings.
    write(dir.path(), "##[add-mask]x/package.json", "{");
    let (code, report, errors) = check_github(dir.path(), &[]);
    assert_eq!(code, 1);
    for line in report.lines().chain(errors.lines()) {
        assert!(
            ["::error", "::notice", "::warning", "score: "]
                .iter()
                .any(|start| line.starts_with(start))
                || line.ends_with("suggestions"),
            "{line}"
        );
    }
    assert!(report.contains("%0A- ::stop-commands::x 100%250A::error::y"));
    assert!(errors.contains("::warning::cannot parse ##[add-mask]x/package.json"));
}

#[test]
fn github_keeps_the_place_of_what_it_does_not_annotate() {
    let dir = repo(&[]);
    let links = "[a](old.md)\n".repeat(11);
    write(dir.path(), "CLAUDE.md", &format!("@AGENTS.md\n{links}"));
    let (_, report, _) = check_github(dir.path(), &[]);
    assert!(report.contains("line=11::`old.md` does not exist\n"));
    assert!(report.contains("line=12::CLAUDE.md:12: `old.md` does not exist\n"));
}

#[test]
fn github_also_shows_why_the_check_cannot_run() {
    let dir = repo(&[]);
    write(dir.path(), "AGENTS.md", "<!-- repo-brief:start -->\n");
    let (code, _, errors) = check_github(dir.path(), &[]);
    assert_eq!(code, 2);
    assert!(errors.starts_with("::error::AGENTS.md has incomplete"));
}

/// The suggestions about package managers for a repository that uses pnpm, plus the given files.
fn other_managers(files: &[(&str, &str)], notes: &str) -> String {
    let dir = repo(&[("package.json", PACKAGE)]);
    fs::remove_file(dir.path().join("package-lock.json")).unwrap();
    write(dir.path(), "pnpm-lock.yaml", "");
    for (path, text) in files {
        write(dir.path(), path, text);
    }
    assert!(run(&[dir.path().to_str().unwrap()]).status.success());
    let path = dir.path().join("AGENTS.md");
    let text = fs::read_to_string(&path).unwrap();
    fs::write(path, format!("{text}\n{notes}\n")).unwrap();
    let (code, report) = check(dir.path());
    assert_eq!(code, 0, "{notes}: {report}");
    assert!(report.contains("score: 100/100"), "{notes}: {report}");
    let lines = report
        .lines()
        .filter(|line| line.contains("but the project uses"));
    lines.map(|line| format!("{line}\n")).collect()
}

#[test]
fn suggests_the_package_manager_of_the_project() {
    let report = other_managers(
        &[],
        "Install with `npm install` and test with `npm test` or `npm run lint`.",
    );
    assert!(
        report.ends_with(
            ": suggestion: `npm install`, `npm test` and `npm run lint` are mentioned, but the \
             project uses pnpm\n"
        ),
        "{report}"
    );
    assert!(report.starts_with("AGENTS.md:"), "{report}");

    for (notes, command) in [
        ("Run `CI=1 npm --prefix web ci`.", "npm ci"),
        ("Run `cd web && yarn add zod`.", "yarn add"),
        ("Run `yarn lint`.", "yarn lint"),
        ("Run `bun run lint`.", "bun run lint"),
        ("```sh\n$ yarn\n```", "yarn"),
        (
            "```sh\npnpm install\nnpm run lint -- -g x\n```",
            "npm run lint",
        ),
        ("## Never\n\n- x\n\n## Install\n\n`npm i`", "npm i"),
        ("Never:\n\n- x\n\nFirst, `npm i`.", "npm i"),
        ("- Never x\n- `npm i`", "npm i"),
    ] {
        let report = other_managers(&[], notes);
        let expected = format!("`{command}` is mentioned, but the project uses pnpm\n");
        assert!(report.ends_with(&expected), "{notes}: {report}");
        assert_eq!(report.lines().count(), 1, "{notes}: {report}");
    }
}

#[test]
fn accepts_other_package_managers_when_the_text_can_be_right() {
    for notes in [
        // Not about the dependencies of the project.
        "`npm install -g vercel`, `npm i --global x`, `npm install --location=global x`",
        "`yarn global add x`, `npm publish`, `npm view x`, `npx vitest`, `npm --version`",
        "`bun test`, `bun run src/index.ts`, `yarn` and `npm`",
        "Users install it with `npm install shop` or `yarn add shop@latest`.",
        // The text rejects it.
        "Never run `npm install`.",
        "Don’t use `npm install`.",
        "Use the workspace scripts instead of `npm run lint`.",
        "Do not install dependencies\nwith `npm install`.",
        "## Do not\n\n- `npm install`",
        "Never run:\n\n- `npm install`\n- `yarn add x`",
        "Never run:\n\n```sh\nnpm install\n```",
        "- Never run these\n  - `npm install`",
        "```sh\n# Wrong\nnpm install\n```",
        "```sh\nnpm install # never\n```",
        // It gives both.
        "| `npm install` | `pnpm install` |",
        "```sh\nnpm install # or pnpm install\n```",
        "<!-- `npm install` -->",
    ] {
        assert_eq!(other_managers(&[], notes), "", "{notes}");
    }
}

#[test]
fn several_package_managers_are_accepted() {
    let notes = "Run `npm install`.";
    let nested = ("web/package.json", "{}");
    assert_ne!(other_managers(&[nested], notes), "");
    for files in [
        vec![("yarn.lock", "")],
        vec![nested, ("web/package-lock.json", "{}")],
        vec![("web/package.json", r#"{"packageManager": "npm@11.0.0"}"#)],
    ] {
        assert_eq!(other_managers(&files, notes), "", "{files:?}");
    }

    // The root does not say which one it uses.
    let dir = TempDir::new().unwrap();
    write(dir.path(), "package.json", "{}");
    write(dir.path(), "web/package.json", "{}");
    write(dir.path(), "web/pnpm-lock.yaml", "");
    write(dir.path(), "AGENTS.md", notes);
    let (_, report) = check(dir.path());
    assert!(!report.contains("the project uses"), "{report}");
}

#[test]
fn package_managers_are_compared_in_every_instruction_file() {
    let report = other_managers(&[("GEMINI.md", "Run `yarn install`.\n")], "");
    assert_eq!(
        report,
        "GEMINI.md:1: suggestion: `yarn install` is mentioned, but the project uses pnpm\n"
    );
}

/// A text with exactly this many bytes.
fn text_of(bytes: usize) -> String {
    format!("{}\n", "a".repeat(bytes - 1))
}

#[test]
fn a_file_longer_than_what_codex_reads_is_a_suggestion() {
    let dir = repo(&[]);
    let path = dir.path().join("AGENTS.md");
    let text = fs::read_to_string(&path).unwrap();
    let fill = |total: usize| format!("{text}{}", text_of(total - text.len()));

    fs::write(&path, fill(32 * 1024)).unwrap();
    assert!(check(dir.path()).1.starts_with("0 errors, 0 suggestions\n"));

    fs::write(&path, fill(32 * 1024 + 1)).unwrap();
    assert_eq!(
        check(dir.path()),
        (
            0,
            "AGENTS.md: suggestion: it has 32769 bytes, and Codex stops reading at 32768 (its \
             default); shorten it or move details to files that the text mentions\n\
             0 errors, 1 suggestion\nscore: 100/100\n"
                .to_owned()
        )
    );
}

#[test]
fn nested_files_count_together_with_their_parents_once() {
    let half = text_of(17_000);
    let dir = repo(&[
        ("apps/AGENTS.md", &half),
        ("apps/web/AGENTS.md", &half),
        ("apps/web/admin/AGENTS.md", &half),
        // Neither a sibling nor an empty file adds to the others.
        ("libs/AGENTS.md", &half),
        ("libs/empty/AGENTS.md", "\n"),
        ("examples/AGENTS.md", &text_of(40_000)),
    ]);
    let root = fs::read(dir.path().join("AGENTS.md")).unwrap().len();
    let (code, report) = check(dir.path());
    assert_eq!(code, 0);
    assert!(
        report.starts_with(&format!(
            "apps/web/AGENTS.md: suggestion: it has {} bytes together with those of its parent \
             directories, and Codex",
            root + 34_000
        )),
        "{report}"
    );
    assert!(report.contains("0 errors, 1 suggestion\n"), "{report}");
}

#[test]
fn the_codex_configuration_of_the_repository_sets_the_limit() {
    let long = text_of(40_000);
    for (config, expected) in [
        ("project_doc_max_bytes = 65536\n", None),
        ("project_doc_max_bytes = 0\n", None),
        (
            "project_doc_max_bytes = 20000\n",
            Some("20000 (set in `.codex/config.toml`)"),
        ),
        ("model = \"x\"\n", Some("32768 (its default)")),
        ("not toml", Some("32768 (its default)")),
    ] {
        let dir = repo(&[("apps/AGENTS.md", &long), (".codex/config.toml", config)]);
        let (_, report) = check(dir.path());
        match expected {
            Some(expected) => assert!(report.contains(expected), "{config}: {report}"),
            None => assert!(report.contains(" 0 suggestions"), "{config}: {report}"),
        }
    }

    // The closest one wins.
    let dir = repo(&[
        ("apps/AGENTS.md", &long),
        (".codex/config.toml", "project_doc_max_bytes = 20000\n"),
        ("apps/.codex/config.toml", "project_doc_max_bytes = 65536\n"),
    ]);
    assert!(check(dir.path()).1.contains(" 0 suggestions"));
}

#[test]
fn an_override_counts_in_place_of_the_file_next_to_it() {
    let dir = repo(&[
        ("apps/AGENTS.md", &text_of(40_000)),
        ("apps/AGENTS.override.md", "Use tabs.\n"),
        ("libs/AGENTS.md", "Use tabs.\n"),
        ("libs/AGENTS.override.md", &text_of(40_000)),
    ]);
    let (_, report) = check(dir.path());
    assert!(
        report.starts_with("libs/AGENTS.override.md: suggestion: "),
        "{report}"
    );
    assert!(report.contains("0 errors, 1 suggestion\n"), "{report}");
}

/// Exit code and output of `check --format json`.
fn check_json(root: &Path, options: &[&str]) -> (i32, Value) {
    let mut args = vec!["check", root.to_str().unwrap(), "--format", "json"];
    args.extend(options);
    let output = run(&args);
    let report = serde_json::from_slice(&output.stdout).expect("only JSON in the output");
    (output.status.code().unwrap(), report)
}

/// The `id` of each finding or loss, without repetitions.
fn ids(list: &Value) -> Vec<&str> {
    let mut ids: Vec<_> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["id"].as_str().unwrap())
        .collect();
    ids.sort_unstable();
    ids.dedup();
    ids
}

#[test]
fn json_has_the_score_and_the_findings() {
    let dir = repo(&[]);
    write(dir.path(), "CLAUDE.md", "@AGENTS.md\n\nSee `src/old.ts`.\n");
    fs::remove_file(dir.path().join("package-lock.json")).unwrap();
    let (code, report) = check_json(dir.path(), &[]);
    assert_eq!(code, 1);
    assert_eq!(
        report,
        json!({
            "schema_version": 1,
            "repo_brief_version": env!("CARGO_PKG_VERSION"),
            "score": 85,
            "losses": [
                {"id": "instructions", "points": 10},
                {"id": "lockfile", "points": 5},
            ],
            "not_measured": [],
            "findings": [
                {
                    "severity": "error",
                    "id": "outdated-block",
                    "file": "AGENTS.md",
                    "line": null,
                    "message": "the generated block is out of date; run `repo-brief` to update it",
                    "details": ["- - Install: `npm ci`", "+ - Install: `npm install`"],
                },
                {
                    "severity": "error",
                    "id": "missing-path",
                    "file": "CLAUDE.md",
                    "line": 3,
                    "message": "`src/old.ts` does not exist",
                    "details": [],
                },
                {
                    "severity": "suggestion",
                    "id": "missing-lockfile",
                    "file": null,
                    "line": null,
                    "message": "`package.json` has no lockfile; commit the one that your \
                                package manager creates",
                    "details": [],
                },
            ],
        })
    );
}

#[test]
fn json_without_findings_has_empty_lists() {
    let dir = repo(&[]);
    let clean = json!({
        "schema_version": 1,
            "repo_brief_version": env!("CARGO_PKG_VERSION"),
        "score": 100,
        "losses": [],
        "not_measured": [],
        "findings": [],
    });
    assert_eq!(check_json(dir.path(), &[]), (0, clean));
}

#[test]
fn json_says_what_was_not_measured() {
    let dir = TempDir::new().unwrap();
    write(dir.path(), "Makefile", "test:\n\t./run\n");
    let (_, report) = check_json(dir.path(), &[]);
    assert_eq!(
        report["not_measured"],
        json!([{"id": "tests", "languages": []}, {"id": "linter", "languages": []}])
    );
    write(dir.path(), "main.cpp", "");
    let (_, report) = check_json(dir.path(), &[]);
    assert_eq!(
        report["not_measured"],
        json!([
            {"id": "tests", "languages": ["C++"]},
            {"id": "linter", "languages": ["C++"]},
        ])
    );
}

#[test]
fn json_without_a_score_says_null() {
    let dir = TempDir::new().unwrap();
    let (code, report) = check_json(dir.path(), &[]);
    assert_eq!((code, &report["score"]), (1, &Value::Null));
    assert_eq!(report["losses"], json!([]));
    assert_eq!(report["not_measured"], json!([]));
    assert_eq!(ids(&report["findings"]), ["missing-agents-md"]);
    assert_eq!(check_json(dir.path(), &["--min-score", "50"]).0, 2);
}

/// Programs depend on these names, so changing one needs a new `schema_version`.
#[test]
fn json_ids_do_not_change() {
    let dir = repo(&[("a/package.json", r#"{"scripts": {"e2e": "x"}}"#)]);
    let agents = dir.path().join("AGENTS.md");
    let text = fs::read_to_string(&agents).unwrap();
    fs::write(&agents, text.replace("npm run test", "npm run old")).unwrap();
    write(
        dir.path(),
        "CLAUDE.md",
        "`npm run nope` a\u{200B}b\n\n`yarn install`\n",
    );
    write(dir.path(), "b/AGENTS.md", "`npm run e2e`\n");
    write(dir.path(), "c/AGENTS.md", &text_of(40_000));
    write(dir.path(), "eslint.config.js", "");
    write(
        dir.path(),
        "package.json",
        r#"{"devDependencies": {"vitest": "4"}}"#,
    );
    write(dir.path(), ".env.example", "A=\n");
    write(dir.path(), "src/api.ts", "fetch(process.env.API_URL)");
    let (_, report) = check_json(dir.path(), &[]);
    assert_eq!(
        ids(&report["findings"]),
        [
            "agents-md-not-imported",
            "instructions-too-long",
            "invisible-characters",
            "missing-language-version",
            "missing-lint-command",
            "missing-script",
            "missing-test-command",
            "other-package-manager",
            "outdated-block",
            "script-in-other-directory",
            "undocumented-variables",
        ]
    );

    let dir = TempDir::new().unwrap();
    write(dir.path(), "AGENTS.md", "[a](old.md)\n");
    write(
        dir.path(),
        "package.json",
        r#"{"dependencies": {"a": "1"}}"#,
    );
    write(dir.path(), ".gitignore", ".env\n");
    write(dir.path(), "src/api.ts", "fetch(process.env.API_URL)");
    let (_, report) = check_json(dir.path(), &[]);
    assert_eq!(
        ids(&report["findings"]),
        [
            "missing-block",
            "missing-ci",
            "missing-env-example",
            "missing-language-version",
            "missing-linter",
            "missing-lockfile",
            "missing-path",
            "missing-tests",
        ]
    );
    assert_eq!(
        ids(&report["losses"]),
        [
            "ci",
            "env-example",
            "instructions",
            "language-version",
            "linter",
            "lockfile",
            "tests",
        ]
    );

    fs::remove_file(dir.path().join("AGENTS.md")).unwrap();
    let (_, report) = check_json(dir.path(), &[]);
    assert!(ids(&report["losses"]).contains(&"agents-md"));

    let dir = repo(&[(".github/workflows/ci.yml", DEPLOY)]);
    let (_, report) = check_json(dir.path(), &[]);
    assert_eq!(ids(&report["findings"]), ["unchecked-pull-requests"]);
}

#[test]
fn json_keeps_warnings_and_failures_out_of_the_output() {
    let dir = repo(&[]);
    write(dir.path(), "x/package.json", "{");
    check_json(dir.path(), &[]);

    write(dir.path(), "AGENTS.md", "<!-- repo-brief:start -->\n");
    let output = run(&["check", dir.path().to_str().unwrap(), "--format", "json"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("error: AGENTS.md has incomplete"));
}

/// Saves the result of a repository in a file outside it.
fn save_baseline(root: &Path, file: &Path) {
    let output = run(&["check", root.to_str().unwrap(), "--format", "json"]);
    fs::write(file, output.stdout).unwrap();
}

/// Exit code, report and error output of `check --baseline`.
fn check_baseline(root: &Path, file: &Path, options: &[&str]) -> (i32, String, String) {
    let mut args = vec!["check", root.to_str().unwrap(), "--baseline"];
    args.push(file.to_str().unwrap());
    args.extend(options);
    let output = run(&args);
    (
        output.status.code().unwrap(),
        String::from_utf8(output.stdout).unwrap(),
        String::from_utf8(output.stderr).unwrap(),
    )
}

#[test]
fn a_lower_score_than_the_baseline_fails() {
    let dir = repo(&[]);
    let out = TempDir::new().unwrap();
    let file = out.path().join("base.json");
    save_baseline(dir.path(), &file);
    let (code, report, errors) = check_baseline(dir.path(), &file, &[]);
    assert_eq!((code, errors.as_str()), (0, ""));
    assert!(report.ends_with("\nthe score is still 100\n"), "{report}");

    fs::remove_file(dir.path().join("src/index.test.ts")).unwrap();
    let (code, report, _) = check_baseline(dir.path(), &file, &[]);
    assert_eq!(code, 1);
    assert!(
        report.ends_with("score: 75/100 (-25 tests)\nthe score fell from 100 to 75: -25 tests\n"),
        "{report}"
    );
    let (code, report, _) = check_baseline(dir.path(), &file, &["--format", "github"]);
    assert_eq!(code, 1);
    assert!(report.ends_with("\n::error::the score fell from 100 to 75: -25 tests\n"));
    let (code, report, _) = check_baseline(dir.path(), &file, &["--format", "json"]);
    assert_eq!(code, 1);
    assert_eq!(serde_json::from_str::<Value>(&report).unwrap()["score"], 75);
    let (code, report, _) = check_baseline(dir.path(), &file, &["--min-score", "80"]);
    assert_eq!(code, 1);
    assert!(report.ends_with(
        "the score is below the minimum of 80\nthe score fell from 100 to 75: -25 tests\n"
    ));
}

#[test]
fn only_the_total_is_compared_with_the_baseline() {
    let dir = repo(&[]);
    let out = TempDir::new().unwrap();
    let file = out.path().join("base.json");
    let test = dir.path().join("src/index.test.ts");
    fs::remove_file(&test).unwrap();
    save_baseline(dir.path(), &file);

    fs::write(&test, "test('a', () => {});\n").unwrap();
    let env = [
        (".gitignore", ".env\n"),
        ("src/api.ts", "process.env.API_URL"),
    ];
    for (path, text) in env {
        write(dir.path(), path, text);
    }
    let (code, report, _) = check_baseline(dir.path(), &file, &[]);
    assert_eq!(code, 0, "{report}");
    assert!(
        report.ends_with("\nthe score rose from 75 to 95: -5 .env.example, +25 tests\n"),
        "{report}"
    );
}

#[test]
fn errors_of_the_baseline_still_fail() {
    let dir = repo(&[]);
    let out = TempDir::new().unwrap();
    let file = out.path().join("base.json");
    write(dir.path(), "CLAUDE.md", "@AGENTS.md\n\n[a](old.md)\n");
    save_baseline(dir.path(), &file);
    let (code, report, _) = check_baseline(dir.path(), &file, &[]);
    assert_eq!(code, 1);
    assert!(report.ends_with("\nthe score is still 90\n"), "{report}");
}

#[test]
fn a_baseline_that_cannot_be_compared_does_not_run() {
    let dir = repo(&[]);
    let out = TempDir::new().unwrap();
    let file = out.path().join("base.json");
    let version = env!("CARGO_PKG_VERSION");
    save_baseline(dir.path(), &file);
    let text = fs::read_to_string(&file).unwrap();
    let cases = [
        (
            text.replace(version, "0.0.1"),
            "was made by repo-brief \"0.0.1\"",
        ),
        (
            text.replace(version, "1\\n::error::x"),
            "was made by repo-brief \"1\\n::error::x\"",
        ),
        (
            text.replace("repo_brief_version", "other"),
            "was made by an unknown version",
        ),
        (text.replace("losses", "other"), "is not a result of"),
        (
            text.replace("\"losses\": []", r#""losses": [{"id": "\n::error::x"}]"#),
            "`repo-brief check --format json`\n",
        ),
        (String::new(), "is not a result of"),
    ];
    for (text, message) in cases {
        fs::write(&file, text).unwrap();
        let (code, report, errors) = check_baseline(dir.path(), &file, &[]);
        assert_eq!((code, report.as_str()), (2, ""), "{message}");
        assert!(errors.contains(message), "{errors}");
        assert!(!errors.contains("\n::error"), "{errors}");
    }
    fs::remove_file(&file).unwrap();
    let (code, _, errors) = check_baseline(dir.path(), &file, &[]);
    assert_eq!(code, 2);
    assert!(errors.contains("cannot read the baseline"), "{errors}");
}

#[test]
fn a_missing_score_fails_only_if_the_baseline_had_one() {
    let out = TempDir::new().unwrap();
    let (with, without) = (out.path().join("a.json"), out.path().join("b.json"));
    let known = repo(&[]);
    save_baseline(known.path(), &with);
    let unknown = TempDir::new().unwrap();
    write(unknown.path(), "README.md", "");
    run(&[unknown.path().to_str().unwrap()]);
    save_baseline(unknown.path(), &without);

    let (code, _, errors) = check_baseline(unknown.path(), &with, &[]);
    assert_eq!(code, 2);
    assert!(errors.contains("there is no score"), "{errors}");
    for dir in [&known, &unknown] {
        let (code, _, errors) = check_baseline(dir.path(), &without, &[]);
        assert_eq!(code, 0);
        assert!(
            errors.contains("warning: the baseline has no score"),
            "{errors}"
        );
    }
}

#[test]
fn what_is_no_longer_measured_is_a_warning() {
    let dir = TempDir::new().unwrap();
    let out = TempDir::new().unwrap();
    let file = out.path().join("base.json");
    write(dir.path(), "Makefile", "test:\n\t./run\n");
    write(dir.path(), "main.cpp", "");
    run(&[dir.path().to_str().unwrap()]);
    save_baseline(dir.path(), &file);
    let (code, _, errors) = check_baseline(dir.path(), &file, &[]);
    assert_eq!((code, errors.as_str()), (0, ""));

    let mut before: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    before["not_measured"] = json!([{"id": "linter", "languages": ["C++"]}]);
    fs::write(&file, before.to_string()).unwrap();
    let (code, _, errors) = check_baseline(dir.path(), &file, &[]);
    assert_eq!(code, 0);
    assert!(
        errors.ends_with("unlike in the baseline, so it can be worse: tests\n"),
        "{errors}"
    );
}
