use anyhow::Result;

use super::{Command, Found, Purpose, Repo, ancestors};

const GRADLE: &[&str] = &[
    "build.gradle",
    "build.gradle.kts",
    "settings.gradle",
    "settings.gradle.kts",
];

pub fn detect(repo: &Repo, dir: &str) -> Result<Option<Found>> {
    // Modules are built from the outermost build file, so only that one is reported.
    let (kind, commands) = if repo.first(dir, GRADLE).is_some() {
        if ancestors(dir).any(|parent| repo.first(parent, GRADLE).is_some()) {
            return Ok(None);
        }
        let gradle = if repo.has(dir, "gradlew") {
            "./gradlew"
        } else {
            "gradle"
        };
        (
            "Gradle",
            vec![
                Command::new(Purpose::Build, format!("{gradle} assemble")),
                Command::new(Purpose::Test, format!("{gradle} test")),
            ],
        )
    } else if repo.has(dir, "pom.xml") {
        if ancestors(dir).any(|parent| repo.has(parent, "pom.xml")) {
            return Ok(None);
        }
        let maven = if repo.has(dir, "mvnw") {
            "./mvnw"
        } else {
            "mvn"
        };
        (
            "Maven",
            vec![
                Command::new(Purpose::Build, format!("{maven} package -DskipTests")),
                Command::new(Purpose::Test, format!("{maven} test")),
            ],
        )
    } else {
        return Ok(None);
    };
    Ok(Some(Found {
        kind,
        name: None,
        runtime: None,
        frameworks: Vec::new(),
        commands,
    }))
}
