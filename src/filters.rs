//! Rules for which commits and files count.

/// Lock files and similar machine-written files, matched on file name.
const GENERATED_FILES: &[&str] = &[
    "package-lock.json",
    "npm-shrinkwrap.json",
    "yarn.lock",
    "pnpm-lock.yaml",
    "bun.lockb",
    "Cargo.lock",
    "poetry.lock",
    "uv.lock",
    "Pipfile.lock",
    "composer.lock",
    "Gemfile.lock",
    "flake.lock",
    "go.sum",
];

/// Machine-made files, images (including PostScript, PSTricks and SVG, which git stores as text) and fonts.
const GENERATED_SUFFIXES: &[&str] = &[
    ".min.js", ".min.css", ".map", ".snap", ".lock",
    ".eps", ".ps", ".pst", ".svg", ".png", ".jpg", ".jpeg", ".gif", ".webp", ".ico", ".pdf",
    ".woff", ".woff2", ".ttf", ".otf",
];

/// Directories holding vendored, built or third-party code.
const GENERATED_DIRS: &[&str] = &[
    "node_modules",
    "vendor",
    "vendors",
    "bower_components",
    "dist",
    "__snapshots__",
    "site-packages",
    "dbt_packages",
    ".yarn",
];

/// Whether a file's line changes are machine-made and should not count as written code.
/// `extra` holds user-supplied path fragments that also count as generated.
pub fn is_generated(path: &str, extra: &[String]) -> bool {
    let file_name = path.rsplit('/').next().unwrap_or(path);
    if GENERATED_FILES.contains(&file_name) || GENERATED_SUFFIXES.iter().any(|s| file_name.ends_with(s)) {
        return true;
    }
    let mut dirs = path.split('/');
    dirs.next_back(); // the file name itself
    if dirs.any(|d| GENERATED_DIRS.contains(&d)) {
        return true;
    }
    extra.iter().any(|fragment| !fragment.is_empty() && path.contains(fragment.as_str()))
}

/// Whether a commit was made by automation, or is a copy of a commit made in another repo.
pub fn is_bot(name: &str, email: &str, subject: &str) -> bool {
    let name = name.to_lowercase();
    let email = email.to_lowercase();
    let subject = subject.trim().to_lowercase();

    let has_word = |s: &str, word: &str| s.split(|c: char| !c.is_alphanumeric()).any(|w| w == word);

    if email.is_empty()
        || name.contains("[bot]")
        || email.contains("[bot]")
        || name.contains("github-actions")
        || name.contains("github action")
        || name == "github"
        || name == "github user"
        || name.contains("semantic-release")
        || email.contains("semantic-release")
        || has_word(&name, "bot")
        || has_word(email.split('@').next().unwrap_or(""), "bot")
    {
        return true;
    }

    const CI_SUBJECTS: &[&str] = &[
        "[skip ci]",
        "update targetrevision",
        "update kustomization for image",
        "reset preview tags",
        "commit by gitadd command", // screenshot_diff baseline uploads
    ];
    if CI_SUBJECTS.iter().any(|s| subject.contains(s)) {
        return true;
    }
    // CI sync commits ("Merge <sha> into <sha> [siyavula.portal]") and image bumps
    // ("chore: update emas-theme image <sha> [emas-responsive-theme]", "Tag images").
    if subject.starts_with("merge ")
        || subject.starts_with("tag images")
        || ((subject.starts_with("chore: update ") || subject.starts_with("update "))
            && (has_word(&subject, "image") || has_word(&subject, "images"))
            && subject.split_whitespace().any(looks_like_ref))
    {
        return true;
    }
    is_mirrored(&subject)
}

/// A commit sha ("2c3b92a8") or release version ("v3.107.2"), possibly after "name:" as in image tags.
fn looks_like_ref(word: &str) -> bool {
    let word = word.rsplit(':').next().unwrap_or(word);
    let is_sha = word.len() >= 7 && word.chars().all(|c| c.is_ascii_hexdigit()) && word.chars().any(|c| c.is_ascii_digit());
    let is_version = word.strip_prefix('v').is_some_and(|v| v.split('.').count() == 3 && v.split('.').all(|p| p.parse::<u32>().is_ok()));
    is_sha || is_version
}

/// Commits copied in from another repo carry a "[repo <sha>]" tag, e.g. "chore: Formatting [emas-theme 1a2b3c4]".
/// They are already counted in the repo they came from.
fn is_mirrored(subject: &str) -> bool {
    let mut rest = subject;
    while let Some(open) = rest.find('[') {
        let after = &rest[open + 1..];
        let Some(close) = after.find(']') else { break };
        let mut words = after[..close].split_whitespace();
        if let (Some(_repo), Some(sha), None) = (words.next(), words.next(), words.next())
            && (7..=40).contains(&sha.len())
            && sha.chars().all(|c| c.is_ascii_hexdigit())
        {
            return true;
        }
        rest = &after[close + 1..];
    }
    false
}

/// The conventional-commit type of a subject ("feat(api): x" -> "feat"), or "other".
pub fn commit_type(subject: &str) -> &'static str {
    let s = subject.trim().to_lowercase();
    if s.starts_with("revert") {
        return "revert";
    }
    let Some((head, _)) = s.split_once(':') else { return "other" };
    let head = head.split('(').next().unwrap_or("").trim().trim_end_matches('!');
    match head {
        "feat" | "feature" => "feat",
        "fix" | "bugfix" | "hotfix" => "fix",
        "chore" => "chore",
        "docs" | "doc" => "docs",
        "refactor" => "refactor",
        "test" | "tests" => "test",
        "perf" => "perf",
        "ci" => "ci",
        "build" | "deps" => "build",
        "style" => "style",
        _ => "other",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_paths() {
        let none: Vec<String> = vec![];
        assert!(is_generated("package-lock.json", &none));
        assert!(is_generated("frontend/yarn.lock", &none));
        assert!(is_generated("static/app.min.js", &none));
        assert!(is_generated("a/node_modules/x/index.js", &none));
        assert!(is_generated("vendor/lib.py", &none));
        assert!(!is_generated("src/vendor.py", &none));
        assert!(!is_generated("src/app.py", &none));
        assert!(is_generated("images/organic/benzene.eps", &none));
        assert!(is_generated("screenshot_diff/home.webp", &none));
        assert!(is_generated("static/gen/x.css", &["static/gen/".to_string()]));
    }

    #[test]
    fn bots() {
        assert!(is_bot("dependabot[bot]", "49699333+dependabot[bot]@users.noreply.github.com", "Bump x"));
        assert!(is_bot("semantic-release-bot", "semantic-release-bot@martynus.net", "chore(release): 1.0.0"));
        assert!(is_bot("Jane Doe", "jane@example.com", "chore(release): 3.107.2 [skip ci]"));
        assert!(is_bot("Jane Doe", "jane@example.com", "Merge 1a2b3c4 into 5d6e7f8  [siyavula.portal]"));
        assert!(is_bot("Jane Doe", "jane@example.com", "chore: update emas-theme image 2c3b92a8 [emas-responsive-theme] (@jane)"));
        assert!(is_bot("Jane Doe", "jane@example.com", "Tag images [skip ci]"));
        assert!(is_bot("Jane Doe", "jane@example.com", "chore: Formatting  [emas-theme 1a2b3c4d]"));
        assert!(is_bot("Jane Doe", "", "anything"));
        assert!(is_bot("Jane Doe", "jane@example.com", "commit by gitadd command"));

        assert!(!is_bot("Ann Abbott", "ann@example.com", "feat: add login"));
        assert!(!is_bot("Jane Doe", "jane@example.com", "fix: robot arm [siyavula.portal]"));
        assert!(is_bot("Jane Doe", "jane@example.com", "Update warehouse-admin image to 1a2b3c4d"));
        assert!(is_bot("Jane Doe", "jane@example.com", "chore: update warehouse production images to v1.2.3"));
        assert!(!is_bot("Jane Doe", "jane@example.com", "fix: update image upload size"));
        assert!(!is_bot("Jane Doe", "jane@example.com", "Update image upload size"));
        assert!(!is_bot("Jane Doe", "jane@example.com", "Add action buttons"));
    }

    #[test]
    fn types() {
        assert_eq!(commit_type("feat(api): add x"), "feat");
        assert_eq!(commit_type("fix!: break"), "fix");
        assert_eq!(commit_type("Revert \"feat: x\""), "revert");
        assert_eq!(commit_type("Update README"), "other");
        assert_eq!(commit_type("chore(argocd): upgrade"), "chore");
    }
}
