use std::collections::BTreeMap;

use anyhow::{Context, Result};
use serde_json::Value;

use super::publish::Tasks;
use super::{Command, Found, Purpose, Repo, framework, is_task_name, join, version};

const FRAMEWORKS: &[(&str, &str)] = &[
    ("laravel/framework", "Laravel"),
    ("laravel/lumen-framework", "Lumen"),
    ("symfony/framework-bundle", "Symfony"),
    ("cakephp/cakephp", "CakePHP"),
    ("codeigniter4/framework", "CodeIgniter"),
    ("slim/slim", "Slim"),
];

pub fn detect(repo: &Repo, dir: &str) -> Result<Option<Found>> {
    let Some(text) = repo.read(dir, "composer.json") else {
        return Ok(None);
    };
    let composer: Value = serde_json::from_str(&text)
        .with_context(|| format!("cannot parse {}", join(dir, "composer.json")))?;
    let constraint = |name: &str| {
        ["require", "require-dev"]
            .iter()
            .find_map(|section| composer.get(section)?.get(name)?.as_str())
    };
    let uses = |name: &str| constraint(name).is_some();

    let tasks = Tasks::new(&texts(&composer), &["composer"]);
    let mut commands: Vec<_> = composer
        .get("scripts")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter(|(name, _)| is_task_name(name))
        .filter_map(|(name, _)| {
            let purpose = tasks.purpose(name)?;
            Some(Command::new(purpose, format!("composer run {name}")))
        })
        .collect();
    commands.push(Command::new(Purpose::Install, "composer install"));

    // The project's own scripts win over the usual way to call each tool.
    let mut add = |purpose, run: &str| {
        if !commands.iter().any(|command| command.purpose == purpose) {
            commands.push(Command::new(purpose, run));
        }
    };
    let laravel = repo
        .has(dir, "artisan")
        .then(|| constraint("laravel/framework"))
        .flatten();
    if laravel.is_some() {
        // Without a key every request fails, but a new key would break the data of an existing one.
        if repo.has(dir, ".env.example") {
            add(
                Purpose::Setup,
                "test -f .env || (cp .env.example .env && php artisan key:generate)",
            );
        }
        add(Purpose::Develop, "php artisan serve");
    }
    if laravel.and_then(first_number) >= Some(7) {
        add(Purpose::Test, "php artisan test");
    } else if uses("pestphp/pest") {
        add(Purpose::Test, "vendor/bin/pest");
    } else if repo.has(dir, "bin/phpunit") {
        add(Purpose::Test, "php bin/phpunit");
    } else if uses("phpunit/phpunit") {
        add(Purpose::Test, "vendor/bin/phpunit");
    }
    if uses("squizlabs/php_codesniffer")
        && repo
            .first(dir, &["phpcs.xml", "phpcs.xml.dist", ".phpcs.xml"])
            .is_some()
    {
        add(Purpose::Lint, "vendor/bin/phpcs");
    }
    if uses("laravel/pint") {
        add(Purpose::Format, "vendor/bin/pint");
    } else if uses("friendsofphp/php-cs-fixer") {
        add(Purpose::Format, "vendor/bin/php-cs-fixer fix");
    }
    let phpstan = ["phpstan.neon", "phpstan.neon.dist", "phpstan.dist.neon"];
    if repo.first(dir, &phpstan).is_some() {
        add(Purpose::Typecheck, "vendor/bin/phpstan analyse");
    }

    Ok(Some(Found {
        kind: "PHP",
        // New projects keep the name of the template they were created from.
        name: composer
            .get("name")
            .and_then(Value::as_str)
            .filter(|name| *name != "laravel/laravel")
            .map(str::to_owned),
        runtime: runtime(repo, dir, &composer),
        frameworks: FRAMEWORKS
            .iter()
            .filter_map(|(package, name)| Some(framework(name, constraint(package)?)))
            .collect(),
        commands,
    }))
}

/// A Composer script is a command or a list of them. `@name` runs another script.
pub fn texts(composer: &Value) -> BTreeMap<String, String> {
    let line = |line: &str| match line.strip_prefix('@') {
        Some(rest) if rest.starts_with("php ") || rest.starts_with("composer ") => rest.to_owned(),
        Some(rest) => format!("composer run {rest}"),
        None => line.to_owned(),
    };
    composer
        .get("scripts")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .map(|(name, body)| {
            let lines: Vec<_> = match body {
                Value::Array(lines) => lines.iter().filter_map(Value::as_str).map(line).collect(),
                body => body.as_str().map(line).into_iter().collect(),
            };
            (name.clone(), lines.join("\n"))
        })
        .collect()
}

/// The PHP version from composer.json or, failing that, the minimum of the locked framework.
fn runtime(repo: &Repo, dir: &str, composer: &Value) -> Option<String> {
    for path in ["/require/php", "/config/platform/php"] {
        let declared = composer.pointer(path).and_then(Value::as_str);
        if let Some(version) = declared.and_then(version) {
            return Some(format!("PHP {version}"));
        }
    }
    let lock: Value = serde_json::from_str(&repo.read(dir, "composer.lock")?).ok()?;
    let packages = lock.get("packages")?.as_array()?;
    FRAMEWORKS.iter().find_map(|(package, name)| {
        let locked = packages
            .iter()
            .find(|locked| locked.get("name").and_then(Value::as_str) == Some(package))?;
        let version = version(locked.pointer("/require/php")?.as_str()?)?;
        Some(format!("PHP {version} (minimum for {name})"))
    })
}

fn first_number(constraint: &str) -> Option<u32> {
    constraint
        .split(|c: char| !c.is_ascii_digit())
        .find(|part| !part.is_empty())?
        .parse()
        .ok()
}
