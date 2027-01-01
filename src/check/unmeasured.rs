//! What the score takes for granted, because `check` cannot look at it in these languages.
//!
//! Without this, a high score could mean that everything is there or that nobody looked. It
//! never changes the points. What a project does not need is not listed.

use serde::Serialize;

use super::score::Loss;
use super::{env, gaps, testing};
use crate::scan::{Brief, Repo, project_dirs};

/// Something that costs points when it is missing, and that was not looked for. The names of
/// the fields are keys in the JSON report.
#[derive(Debug, Serialize)]
pub struct Unmeasured {
    #[serde(rename = "id")]
    pub loss: Loss,
    /// The languages that `check` cannot read for this. Empty if it recognized none.
    pub languages: Vec<String>,
}

/// Files that say that the project has dependencies to lock or a version to declare, in a
/// place where `check` does not look. Languages without a usual lockfile, such as Java or C#,
/// and those whose manifest always has the version, such as Swift, do not have that row.
const MANIFESTS: &[(&[&str], &[&str], &[Loss])] = &[
    (&["Gemfile"], &["Ruby"], &[Loss::Lockfile, Loss::Version]),
    (
        &["setup.py", "setup.cfg", "Pipfile"],
        &["Python"],
        &[Loss::Lockfile, Loss::Version],
    ),
    (&["mix.exs"], &["Elixir"], &[Loss::Lockfile]),
    (&["pubspec.yaml"], &["Dart"], &[Loss::Lockfile]),
    (&["Package.swift"], &["Swift"], &[Loss::Lockfile]),
    (
        &["pom.xml", "build.gradle", "build.gradle.kts"],
        &["Java", "Kotlin"],
        &[Loss::Version],
    ),
];

/// In the order of the score. `lost` already costs its points, so there is nothing to doubt.
pub fn find(repo: &Repo, brief: &Brief, lost: impl Fn(Loss) -> bool) -> Vec<Unmeasured> {
    let mut found = Vec::new();
    let mut add = |loss, languages| found.push(Unmeasured { loss, languages });
    let main = || {
        gaps::main_language(brief)
            .or(brief.languages.first().map(String::as_str))
            .map(str::to_owned)
            .into_iter()
            .collect::<Vec<_>>()
    };
    if !lost(Loss::Tests)
        && let Some(languages) = testing::unread_languages(brief)
        && testing::has_tests(repo, brief).is_none()
    {
        add(Loss::Tests, languages);
    }
    if !lost(Loss::Linter) && !gaps::has_linter(repo, brief) {
        add(Loss::Linter, main());
    }
    for loss in [Loss::Lockfile, Loss::Version] {
        let languages = unread_manifests(repo, brief, loss);
        if !lost(loss) && !languages.is_empty() {
            add(loss, languages);
        }
    }
    if !lost(Loss::EnvExample)
        && gaps::main_language(brief).is_some_and(|main| !env::reads(main))
        && env::lacks_example(repo)
    {
        add(Loss::EnvExample, main());
    }
    found
}

fn unread_manifests(repo: &Repo, brief: &Brief, loss: Loss) -> Vec<String> {
    let dirs = project_dirs(&repo.files);
    let applies = |language: &str| {
        MANIFESTS.iter().any(|(names, languages, losses)| {
            losses.contains(&loss)
                && languages.contains(&language)
                && dirs.iter().any(|dir| {
                    repo.first(dir, names).is_some()
                        && !(language == "Python" && gaps::reads_python(repo, dir))
                })
        })
    };
    brief
        .languages
        .iter()
        .filter(|language| applies(language))
        .cloned()
        .collect()
}
