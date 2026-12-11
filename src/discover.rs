//! Finding the repos to analyse under a folder.
//!
//! Every git clone under the folder is found, nested ones included. Clones are grouped by
//! their GitHub origin, so a repo checked out in several places (e.g. template_environment
//! inside workshop and inside siyavula.template.processing) is counted once. Each repo is
//! read from its default branch (main or master), whichever local or origin copy is newest.

use anyhow::Result;
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::git::git_out;

#[derive(Debug, Clone, Serialize)]
pub struct Repo {
    /// GitHub repo name, e.g. "emas-responsive-theme".
    pub name: String,
    /// "owner/name".
    pub full_name: String,
    /// The clone read from.
    pub path: PathBuf,
    /// The branch read, e.g. "origin/main".
    pub branch: String,
    #[serde(skip)]
    pub git_ref: String,
    #[serde(skip)]
    tip_time: i64,
    /// A shallow clone: history before its cut-off is missing.
    pub shallow: bool,
    /// Every clone of this repo that was found.
    pub clones: Vec<PathBuf>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Skipped {
    pub path: PathBuf,
    pub reason: String,
}

const SKIP_DIRS: &[&str] = &["node_modules", "target", "venv", "__pycache__", "site-packages"];
const MAX_DEPTH: usize = 8;

pub fn find_clones(root: &Path) -> Vec<PathBuf> {
    let mut clones = Vec::new();
    walk(root, 0, &mut clones);
    clones.sort();
    clones
}

pub fn group_repos(clones: &[PathBuf], org: &str) -> Result<(Vec<Repo>, Vec<Skipped>)> {
    let mut repos: BTreeMap<String, Repo> = BTreeMap::new();
    let mut skipped = Vec::new();
    let mut skip = |path: &Path, reason: String| skipped.push(Skipped { path: path.to_path_buf(), reason });

    for dir in clones {
        let Ok(url) = git_out(dir, &["remote", "get-url", "origin"]) else {
            skip(dir, "no origin remote".into());
            continue;
        };
        let Some((owner, name)) = parse_github(&url) else {
            skip(dir, "origin is not a GitHub repo".into());
            continue;
        };
        if !org.is_empty() && !owner.eq_ignore_ascii_case(org) {
            skip(dir, format!("belongs to {owner}, not {org}"));
            continue;
        }
        let Some((git_ref, tip_time)) = default_branch(dir) else {
            skip(dir, "no main or master branch".into());
            continue;
        };
        let shallow = git_out(dir, &["rev-parse", "--is-shallow-repository"]).is_ok_and(|s| s == "true");
        let full_name = format!("{owner}/{name}");
        let repo = repos.entry(full_name.to_lowercase()).or_insert_with(|| Repo {
            name: name.clone(),
            full_name,
            path: dir.clone(),
            branch: String::new(),
            git_ref: String::new(),
            tip_time: i64::MIN,
            shallow: true,
            clones: Vec::new(),
        });
        repo.clones.push(dir.clone());
        // A full clone beats a shallow one; then the newest wins.
        if (!shallow, tip_time) > (!repo.shallow, repo.tip_time) {
            repo.shallow = shallow;
            repo.path = dir.clone();
            repo.branch = git_ref.trim_start_matches("refs/remotes/").trim_start_matches("refs/heads/").to_string();
            repo.git_ref = git_ref;
            repo.tip_time = tip_time;
        }
    }
    Ok((repos.into_values().collect(), skipped))
}

fn walk(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if dir.join(".git").exists() {
        out.push(dir.to_path_buf());
    }
    if depth >= MAX_DEPTH {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        // file_type() does not follow symlinks, so linked folders are not walked twice.
        if entry.file_type().is_ok_and(|t| t.is_dir()) && !name.starts_with('.') && !SKIP_DIRS.contains(&name.as_ref()) {
            walk(&entry.path(), depth + 1, out);
        }
    }
}

/// "git@github.com:Org/repo.git", "https://github.com/Org/repo" etc. -> ("Org", "repo").
pub fn parse_github(url: &str) -> Option<(String, String)> {
    let url = url.trim().trim_end_matches('/');
    let url = url.strip_suffix(".git").unwrap_or(url);
    let rest = &url[url.find("github.com")? + "github.com".len()..];
    let rest = rest.strip_prefix(':').or_else(|| rest.strip_prefix('/'))?;
    let (owner, name) = rest.split_once('/')?;
    (!owner.is_empty() && !name.is_empty() && !name.contains('/')).then(|| (owner.to_string(), name.to_string()))
}

/// The newest of origin's default branch, origin/main, origin/master, main and master.
fn default_branch(dir: &Path) -> Option<(String, i64)> {
    let mut candidates = vec![
        "refs/remotes/origin/main".to_string(),
        "refs/remotes/origin/master".to_string(),
        "refs/heads/main".to_string(),
        "refs/heads/master".to_string(),
    ];
    if let Ok(head) = git_out(dir, &["symbolic-ref", "-q", "refs/remotes/origin/HEAD"]) {
        candidates.push(head);
    }
    let mut args = vec!["for-each-ref", "--format=%(refname)%09%(committerdate:unix)"];
    args.extend(candidates.iter().map(String::as_str));
    git_out(dir, &args)
        .ok()?
        .lines()
        .filter_map(|line| {
            let (name, time) = line.split_once('\t')?;
            Some((name.to_string(), time.parse::<i64>().ok()?))
        })
        .max_by_key(|(_, time)| *time)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn github_urls() {
        let want = Some(("Siyavula".to_string(), "books".to_string()));
        assert_eq!(parse_github("git@github.com:Siyavula/books.git"), want);
        assert_eq!(parse_github("https://github.com/Siyavula/books"), want);
        assert_eq!(parse_github("https://token@github.com/Siyavula/books.git/"), want);
        assert_eq!(parse_github("ssh://git@github.com/Siyavula/books.git"), want);
        assert_eq!(parse_github("/home/x/repo.bundle"), None);
        assert_eq!(parse_github("git@gitlab.com:Siyavula/books.git"), None);
    }
}
