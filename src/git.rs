//! Running git and parsing its log.

use anyhow::{Context, Result, bail};
use chrono::{DateTime, FixedOffset, Utc};
use std::path::Path;
use std::process::Command;

use crate::filters::is_bot;

/// Runs `git -C dir <args>` and returns its trimmed stdout.
pub fn git_out(dir: &Path, args: &[&str]) -> Result<String> {
    let output = Command::new("git")
        // Fail rather than wait for a password or passphrase nobody will type.
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_SSH_COMMAND", std::env::var("GIT_SSH_COMMAND").unwrap_or_else(|_| "ssh -o BatchMode=yes".into()))
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .context("failed to run git")?;
    if !output.status.success() {
        bail!("git {} failed: {}", args.join(" "), String::from_utf8_lossy(&output.stderr).trim());
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

#[derive(Debug, Clone, PartialEq)]
pub struct FileChange {
    pub path: String,
    pub additions: u64,
    pub deletions: u64,
    /// git showed "-" for the line counts.
    pub binary: bool,
}

#[derive(Debug, Clone)]
pub struct Commit {
    pub hash: String,
    pub name: String,
    pub email: String,
    /// Author date, in the author's own time zone.
    pub time: DateTime<FixedOffset>,
    pub subject: String,
    pub files: Vec<FileChange>,
}

impl Commit {
    pub fn is_bot(&self) -> bool {
        is_bot(&self.name, &self.email, &self.subject)
    }
}

/// Everything read from one repo.
#[derive(Debug, Default)]
pub struct RepoLog {
    /// Commits authored from `from` up to (not including) `to`, bots included.
    pub commits: Vec<Commit>,
    /// (name, email) of every human who authored a commit before `from`.
    pub earlier_authors: Vec<(String, String)>,
    /// Set when the clone is shallow and has no history before `from`: the date its history starts.
    pub shallow_since: Option<DateTime<FixedOffset>>,
}

// Fields are split by \x1f and each commit starts with \x1e, so no subject or name can break parsing.
// %aN/%aE apply .mailmap; %aI is the author date with the author's offset.
const LOG_FORMAT: &str = "--format=%x1e%H%x1f%aN%x1f%aE%x1f%aI%x1f%s";

pub fn read_repo(dir: &Path, git_ref: &str, from: DateTime<Utc>, to: DateTime<Utc>) -> Result<RepoLog> {
    // --since filters on committer date, which is never earlier than the author date,
    // so this returns every commit authored since `from` (plus a few older rebased ones).
    let since = format!("--since={}", from.to_rfc3339());
    let out = git_out(
        dir,
        &[
            "-c", "core.quotepath=false",
            "-c", "log.showSignature=false",
            "log", "--no-merges", "--no-color", "-M", "--numstat", LOG_FORMAT, &since, git_ref, "--",
        ],
    )?;

    let boundary = shallow_boundary(dir);
    let mut log = RepoLog::default();
    for commit in parse_log(&out) {
        // A shallow clone's cut-off commits have no parent to diff against, so git shows them adding the whole tree.
        if boundary.contains(&commit.hash) {
            log.shallow_since = log.shallow_since.max(Some(commit.time));
            continue;
        }
        let t = commit.time.with_timezone(&Utc);
        if t < from {
            if !commit.is_bot() {
                log.earlier_authors.push((commit.name, commit.email));
            }
        } else if t < to {
            log.commits.push(commit);
        }
    }

    let before = format!("--before={}", from.to_rfc3339());
    let out = git_out(dir, &["log", "--no-merges", "--format=%aN%x1f%aE%x1f%s", &before, git_ref, "--"])?;
    for line in out.lines() {
        let mut f = line.splitn(3, '\x1f');
        if let (Some(name), Some(email), Some(subject)) = (f.next(), f.next(), f.next())
            && !is_bot(name, email, subject)
        {
            log.earlier_authors.push((name.to_string(), email.to_string()));
        }
    }
    // Only warn if the cut-off leaves the period without history; a cut-off on a side branch is harmless.
    if log.shallow_since.is_some() && !git_out(dir, &["rev-list", "-1", &before, git_ref, "--"])?.is_empty() {
        log.shallow_since = None;
    }
    log.earlier_authors.sort();
    log.earlier_authors.dedup();
    Ok(log)
}

/// The commits a shallow clone was cut off at (empty for a full clone).
fn shallow_boundary(dir: &Path) -> Vec<String> {
    let Ok(path) = git_out(dir, &["rev-parse", "--git-path", "shallow"]) else { return Vec::new() };
    let path = dir.join(path); // --git-path may be relative to dir
    std::fs::read_to_string(path).map(|s| s.lines().map(str::to_string).collect()).unwrap_or_default()
}

pub fn parse_log(out: &str) -> Vec<Commit> {
    out.split('\x1e').filter_map(parse_record).collect()
}

fn parse_record(record: &str) -> Option<Commit> {
    let mut lines = record.lines();
    let header: Vec<&str> = lines.next()?.splitn(5, '\x1f').collect();
    let [hash, name, email, date, subject] = header[..] else { return None };
    Some(Commit {
        hash: hash.to_string(),
        name: name.to_string(),
        email: email.to_string(),
        time: DateTime::parse_from_rfc3339(date).ok()?,
        subject: subject.to_string(),
        files: lines.filter_map(parse_numstat).collect(),
    })
}

/// "12\t3\tpath" -> FileChange. Binary files ("-\t-\tpath") count as zero lines.
fn parse_numstat(line: &str) -> Option<FileChange> {
    let mut parts = line.splitn(3, '\t');
    let (additions, deletions, path) = (parts.next()?, parts.next()?, parts.next()?);
    Some(FileChange {
        path: rename_target(path),
        additions: additions.parse().unwrap_or(0),
        deletions: deletions.parse().unwrap_or(0),
        binary: additions == "-",
    })
}

/// The new path of a numstat rename: "a/{old => new}/f" -> "a/new/f", "old => new" -> "new".
pub fn rename_target(path: &str) -> String {
    if let (Some(open), Some(close)) = (path.find('{'), path.find('}'))
        && open < close
        && let Some((_, new)) = path[open + 1..close].split_once(" => ")
    {
        return format!("{}{}{}", &path[..open], new, &path[close + 1..]).replace("//", "/");
    }
    match path.split_once(" => ") {
        Some((_, new)) => new.to_string(),
        None => path.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renames() {
        assert_eq!(rename_target("src/{a => b}/x.rs"), "src/b/x.rs");
        assert_eq!(rename_target("src/{ => b}/x.rs"), "src/b/x.rs");
        assert_eq!(rename_target("src/{a => }/x.rs"), "src/x.rs");
        assert_eq!(rename_target("old.rs => new.rs"), "new.rs");
        assert_eq!(rename_target("plain.rs"), "plain.rs");
    }

    #[test]
    fn parses_log() {
        let out = "\x1eabc\x1fJane | Doe\x1fjane@x.org\x1f2026-03-01T22:15:00+02:00\x1ffeat: a|b\n\
                   10\t2\tsrc/a.rs\n-\t-\timg.png\n\n\
                   \x1edef\x1fBob\x1fbob@x.org\x1f2026-03-02T09:00:00Z\x1fdocs: readme\n";
        let commits = parse_log(out);
        assert_eq!(commits.len(), 2);
        assert_eq!(commits[0].name, "Jane | Doe");
        assert_eq!(commits[0].subject, "feat: a|b");
        assert_eq!(commits[0].files.len(), 2);
        assert_eq!(commits[0].files[0], FileChange { path: "src/a.rs".into(), additions: 10, deletions: 2, binary: false });
        assert_eq!(commits[0].files[1].additions, 0);
        assert!(commits[0].files[1].binary);
        assert_eq!(commits[0].time.format("%H").to_string(), "22");
        assert!(commits[1].files.is_empty());
    }
}
