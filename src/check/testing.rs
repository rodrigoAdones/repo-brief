//! Whether the repository has tests, not only a command for them: `cargo test` or
//! `go test` succeed without any.
//!
//! A test counts when its code is there. An empty file, such as the `tests.py` that Django
//! creates, does not, and neither does a test that is commented out.

use super::gaps::is_companion;
use crate::scan::{Brief, Repo, is_sample};

/// Languages in which `is_test` finds tests, and those whose tests are written in them.
const READABLE: &[&str] = &[
    "C#",
    "Dart",
    "Elixir",
    "F#",
    "Go",
    "Java",
    "JavaScript",
    "Kotlin",
    "PHP",
    "Python",
    "Razor",
    "Ruby",
    "Rust",
    "Scala",
    "Svelte",
    "Swift",
    "TypeScript",
    "Visual Basic",
    "Vue",
];
const TEST_DIRS: &[&str] = &[
    "__tests__",
    "cypress",
    "e2e",
    "spec",
    "specs",
    "test",
    "tests",
];

/// `None` when none were found but the repository uses a language that is not read here.
pub fn has_tests(repo: &Repo, brief: &Brief) -> Option<bool> {
    let found = repo.files.iter().any(|file| {
        may_have_tests(file) && repo.read("", file).is_some_and(|text| is_test(file, &text))
    });
    match found {
        true => Some(true),
        false if unread_languages(brief).is_some() => None,
        false => Some(false),
    }
}

/// The languages whose tests `is_test` could miss. `None` if finding no tests means that there
/// are none: some Shell does not change that in a Python project, but C and C++ do.
pub fn unread_languages(brief: &Brief) -> Option<Vec<String>> {
    let readable = |name: &String| READABLE.contains(&name.as_str());
    let is_c = |name: &String| matches!(name.as_str(), "C" | "C++");
    if brief.languages.iter().any(readable) && !brief.languages.iter().any(is_c) {
        return None;
    }
    let unread = brief.languages.iter().filter(|name| !readable(name));
    let (code, other): (Vec<_>, Vec<_>) = unread.cloned().partition(|name| !is_companion(name));
    Some(if code.is_empty() { other } else { code })
}

/// Splits a path into its directories, the name without extension, and the extension.
fn split(path: &str) -> Option<(&str, &str, &str)> {
    let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
    let (stem, extension) = name.rsplit_once('.')?;
    Some((dir, stem, extension))
}

/// Skips files by name, to read as few as possible.
fn may_have_tests(path: &str) -> bool {
    let Some((dir, stem, extension)) = split(path) else {
        return false;
    };
    // Sample projects do not test this one. Below `src`, `com/example` is a Java package.
    if dir
        .split('/')
        .take_while(|part| *part != "src")
        .any(is_sample)
    {
        return false;
    }
    let in_test_dir = dir.split('/').any(|part| TEST_DIRS.contains(&part));
    match extension {
        // Tests can be next to the code or in any file.
        "rs" | "java" | "kt" | "cs" | "fs" | "vb" | "swift" => true,
        "feature" | "bats" => true,
        "go" | "exs" | "dart" => stem.ends_with("_test"),
        "scala" | "groovy" => ["Test", "Tests", "Spec", "Suite"]
            .iter()
            .any(|suffix| stem.ends_with(suffix)),
        "py" => in_test_dir || stem.starts_with("test") || stem.ends_with("_test"),
        "php" => in_test_dir || stem.ends_with("Test"),
        "rb" => in_test_dir || stem.ends_with("_test") || stem.ends_with("_spec"),
        "js" | "jsx" | "mjs" | "cjs" | "ts" | "tsx" | "mts" | "cts" => {
            in_test_dir
                || stem == "test"
                || [".test", ".spec", ".cy", ".e2e", "-test", "_test", "-spec"]
                    .iter()
                    .any(|suffix| stem.ends_with(suffix))
        }
        _ => false,
    }
}

/// Looks for code at the start of a line, which leaves out most comments and strings.
fn is_test(path: &str, text: &str) -> bool {
    let Some((_, stem, extension)) = split(path) else {
        return false;
    };
    let mut lines = text.lines().map(str::trim_start);
    match extension {
        // `#[tokio::test]`, `#[rstest]` and `#[test_case(1)]`, but not `#[cfg(test)]`.
        "rs" => lines.any(|line| {
            line.strip_prefix("#[")
                .is_some_and(|line| last_name(line).contains("test"))
        }),
        "go" => lines.any(|line| {
            ["func Test", "func Fuzz", "func Example"]
                .iter()
                .any(|start| line.starts_with(start))
        }),
        "java" | "kt" => {
            lines.any(|line| {
                line.strip_prefix('@').is_some_and(|line| {
                    matches!(
                        last_name(line),
                        "Test" | "ParameterizedTest" | "RepeatedTest" | "TestFactory" | "Property"
                    )
                }) || line.contains(" extends TestCase")
            }) || (extension == "kt" && text.contains("io.kotest") && text.contains("Spec("))
        }
        // `[Fact]`, F# `[<Fact>]` and Visual Basic `<Fact>`.
        "cs" | "fs" | "vb" => {
            lines.any(|line| {
                let attribute = line.trim_start_matches(['[', '<']);
                attribute.len() < line.len() && {
                    let name = last_name(attribute);
                    matches!(
                        name,
                        "Test" | "TestCase" | "TestCaseSource" | "TestMethod" | "DataTestMethod"
                    ) || name.ends_with("Fact")
                        || name.ends_with("Theory")
                }
            }) || (extension == "fs" && text.contains("open Expecto") && text.contains("test"))
        }
        // Not `def test(model)`, which evaluates a model in many machine learning projects.
        "py" => lines.any(|line| {
            line.trim_start_matches("async ")
                .strip_prefix("def test")
                .is_some_and(|rest| rest.starts_with(|c: char| c == '_' || c.is_ascii_uppercase()))
        }),
        "php" => lines.any(|line| {
            calls_test(line)
                || line.starts_with("#[Test")
                || line
                    .trim_start_matches(['/', '*', ' '])
                    .starts_with("@test")
                || (!line.starts_with(['/', '*', '#'])
                    && (line.contains("function test")
                        || (stem.ends_with("Cest") && line.contains("public function "))))
        }),
        "rb" => lines.any(|line| {
            [
                "def test_",
                "test ",
                "it ",
                "it(",
                "specify ",
                "scenario ",
                "should ",
            ]
            .iter()
            .any(|start| line.starts_with(start))
        }),
        "swift" => lines.any(|line| {
            line.starts_with("@Test")
                || (!line.starts_with(['/', '*']) && line.contains("func test"))
        }),
        "exs" => lines.any(|line| line.starts_with("test ") || line.starts_with("property ")),
        "dart" => lines.any(|line| calls_test(line) || line.starts_with("testWidgets(")),
        "feature" => lines.any(|line| line.starts_with("Scenario") || line.starts_with("Example")),
        "bats" => lines.any(|line| line.starts_with("@test")),
        // Their test styles are many, so any code in a file with such a name counts.
        "scala" | "groovy" => lines.any(|line| line.contains("class ")),
        _ => lines.any(calls_test),
    }
}

/// `rstest` in `rstest::rstest(...)]`: the last part of the path at the start of the text.
fn last_name(text: &str) -> &str {
    let end = text
        .find(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '_' | ':' | '.'))
        .unwrap_or(text.len());
    text[..end].rsplit([':', '.']).next().unwrap_or_default()
}

/// `test(`, `it.each(`, `Deno.test(`, `authTest(` or `ruleTester.run(`.
fn calls_test(line: &str) -> bool {
    let line = line.trim_start_matches("await ");
    let end = line
        .find(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '_' | '$' | '.'))
        .unwrap_or(line.len());
    line[end..].starts_with(['(', '<', '`'])
        && line[..end].split('.').any(|part| {
            let part = part.to_ascii_lowercase();
            matches!(part.as_str(), "it" | "specify")
                || part.ends_with("test")
                || part.ends_with("tester")
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(path: &str, text: &str) -> bool {
        may_have_tests(path) && is_test(path, text)
    }

    #[test]
    fn finds_tests() {
        for (path, text) in [
            ("src/lib.rs", "mod tests {\n    #[test]\n    fn a() {}"),
            ("tests/a.rs", "#[tokio::test(flavor = \"x\")]"),
            ("tests/a.rs", "#[rstest]"),
            ("pkg/a_test.go", "func TestA(t *testing.T) {"),
            (
                "src/test/java/com/example/AppTest.java",
                "    @Test\n    void a() {}",
            ),
            ("a/ATest.java", "@org.junit.jupiter.api.Test"),
            ("a/ATest.java", "public class ATest extends TestCase {"),
            (
                "a/ASpec.kt",
                "import io.kotest.core.spec.style.StringSpec\nclass A : StringSpec({",
            ),
            ("Api.Tests/A.cs", "    [Fact]"),
            ("Api.Tests/A.cs", "[Test, Category(\"x\")]"),
            ("A.fs", "[<Theory>]"),
            ("A.vb", "<TestMethod()>"),
            ("tests/test_a.py", "async def test_a():"),
            ("app/tests.py", "class A(TestCase):\n    def testA(self):"),
            ("tests/Unit/ATest.php", "    public function test_a(): void"),
            ("tests/Unit/ATest.php", "    /** @test */"),
            ("tests/Feature/a.php", "it('works', function () {"),
            ("src/a.test.ts", "  it('a', () => {"),
            ("src/a.spec.tsx", "test.each([1])('a', () => {"),
            ("a_test.ts", "Deno.test(\"a\", () => {"),
            ("test/a.js", "ruleTester.run('a', rule, {"),
            ("spec/a_spec.rb", "  it \"works\" do"),
            ("test/a_test.exs", "  test \"a\" do"),
            ("test/a_test.dart", "  testWidgets('a', (tester) async {"),
            ("Tests/ATests.swift", "    func testA() {"),
            ("src/ASuite.scala", "class ASuite extends AnyFunSuite {"),
            ("features/a.feature", "  Scenario: a"),
        ] {
            assert!(found(path, text), "{path}: {text}");
        }
    }

    #[test]
    fn ignores_what_only_looks_like_a_test() {
        for (path, text) in [
            ("src/lib.rs", "#[cfg(test)]\nmod tests {}"),
            ("src/lib.rs", "// #[test]"),
            ("pkg/a_test.go", "package pkg"),
            ("pkg/a.go", "func TestConnection() {"),
            ("src/main/java/App.java", "// @Test\n@TestConfiguration"),
            ("A.cs", "[TestFixture]\n// [Fact]"),
            (
                "app/tests.py",
                "from django.test import TestCase\n# Create your tests here.",
            ),
            ("test.py", "def test(model, loader):"),
            ("src/a.test.ts", "// it('a')\nawait(x)"),
            ("src/a.ts", "test(value)"),
            ("tests/TestCase.php", "abstract class TestCase extends Base"),
            ("tests/fixtures/a.test.js", "it('a', () => {"),
        ] {
            assert!(!found(path, text), "{path}: {text}");
        }
    }
}
