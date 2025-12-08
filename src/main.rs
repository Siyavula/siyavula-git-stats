use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use clap::Parser;
use std::collections::HashSet;
use std::io::{self, Write};
use std::path::Path;
use std::process::Command;

fn format_number(n: i32) -> String {
    let s = n.abs().to_string();
    let mut result = String::new();
    let mut count = 0;

    for c in s.chars().rev() {
        if count > 0 && count % 3 == 0 {
            result.push(',');
        }
        result.push(c);
        count += 1;
    }

    if n < 0 {
        result.push('-');
    }

    result.chars().rev().collect()
}

fn format_usize(n: usize) -> String {
    let s = n.to_string();
    let mut result = String::new();
    let mut count = 0;

    for c in s.chars().rev() {
        if count > 0 && count % 3 == 0 {
            result.push(',');
        }
        result.push(c);
        count += 1;
    }

    result.chars().rev().collect()
}

#[derive(Parser, Debug)]
#[command(author, version, about = "Get git repository statistics from local clones", long_about = None)]
struct Args {
    /// Path to directory containing git repositories
    #[arg(short, long)]
    path: String,

    /// Start date for statistics (ISO 8601 format, e.g., 2024-01-01T00:00:00Z)
    #[arg(short, long)]
    since: Option<DateTime<Utc>>,

    /// End date for statistics (ISO 8601 format, e.g., 2024-12-31T23:59:59Z)
    #[arg(short, long)]
    until: Option<DateTime<Utc>>,

    /// Only include these repositories (comma-separated list, e.g., "repo1,repo2,repo3")
    #[arg(short, long, value_delimiter = ',')]
    include: Option<Vec<String>>,
}

#[derive(Debug, Default)]
struct Stats {
    total_repos: usize,
    total_commits: usize,
    total_additions: i32,
    total_deletions: i32,
    contributors: HashSet<String>,
}

#[derive(Debug, Default)]
struct RepoStats {
    name: String,
    commits: usize,
    additions: i32,
    deletions: i32,
    contributors: HashSet<String>,
    files_changed: usize,
    file_changes: std::collections::HashMap<String, FileChangeStats>,
}

#[derive(Debug, Default, Clone)]
struct FileChangeStats {
    changes: usize,
    additions: i32,
    deletions: i32,
}

fn is_bot_commit(author_name: &str, author_email: &str, commit_message: &str) -> bool {
    // Check if author name contains bot indicators
    let name_lower = author_name.to_lowercase();
    if name_lower.contains("bot") || name_lower.contains("action") || name_lower == "github user" {
        return true;
    }

    // Check if email contains bot indicators
    let email_lower = author_email.to_lowercase();
    if email_lower.contains("bot")
        || email_lower.contains("action")
        || email_lower.contains("semantic-release")
        || email_lower.is_empty() {
        return true;
    }

    // Check commit message for bot indicators
    let message_lower = commit_message.to_lowercase();
    if message_lower.contains("[skip ci]")
        || message_lower.contains("update targetrevision")
        || message_lower.contains("reset preview tags")
        || message_lower.contains("update kustomization for image")
        || message_lower.starts_with("merge pull request")
        || message_lower.starts_with("merge ")
        || (message_lower.contains('[') && message_lower.contains(']') &&
            (message_lower.contains("siyavula.") || message_lower.contains("emas-"))) {
        return true;
    }

    false
}

fn get_local_repo_stats(
    repo_path: &Path,
    since: Option<DateTime<Utc>>,
    until: Option<DateTime<Utc>>,
) -> Result<RepoStats> {
    let mut stats = RepoStats::default();

    // Build git log command with date filters - only count main branch
    // Format: hash|author_name|author_email|commit_subject
    let mut args = vec!["log", "--numstat", "--pretty=format:%H|%an|%ae|%s", "main"];

    let since_str;
    let until_str;

    if let Some(since_date) = since {
        since_str = format!("--since={}", since_date.to_rfc3339());
        args.push(&since_str);
    }

    if let Some(until_date) = until {
        until_str = format!("--until={}", until_date.to_rfc3339());
        args.push(&until_str);
    }

    let output = Command::new("git")
        .current_dir(repo_path)
        .args(&args)
        .output()
        .context("Failed to execute git log")?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        anyhow::bail!("Git command failed: {}", stderr);
    }

    let log_output = String::from_utf8_lossy(&output.stdout);

    let mut current_author_name = String::new();
    let mut current_author_email = String::new();
    let mut skip_current_commit = false;

    for line in log_output.lines() {
        if line.contains('|') {
            // Commit header line: hash|author_name|author_email|commit_message
            let parts: Vec<&str> = line.split('|').collect();
            if parts.len() >= 4 {
                current_author_name = parts[1].to_string();
                current_author_email = parts[2].to_string();
                let commit_message = parts[3].to_string();

                // Check if this is a bot commit
                skip_current_commit = is_bot_commit(&current_author_name, &current_author_email, &commit_message);

                if !skip_current_commit {
                    stats.commits += 1;
                    stats.contributors.insert(current_author_name.clone());
                }
            }
        } else if !line.is_empty() && !skip_current_commit {
            // Stat line: additions deletions filename
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() >= 3 {
                stats.files_changed += 1;
                let filename = parts[2].to_string();

                if let (Ok(additions), Ok(deletions)) = (parts[0].parse::<i32>(), parts[1].parse::<i32>()) {
                    stats.additions += additions;
                    stats.deletions += deletions;

                    // Track per-file stats
                    let file_stats = stats.file_changes.entry(filename).or_insert(FileChangeStats::default());
                    file_stats.changes += 1;
                    file_stats.additions += additions;
                    file_stats.deletions += deletions;
                }
            }
        }
    }

    Ok(stats)
}

fn main() -> Result<()> {
    let args = Args::parse();

    println!("\n=== Git Repository Statistics ===\n");
    println!("Path: {}", args.path);
    println!("Branch: main");

    if let Some(since) = args.since {
        println!("Period start: {}", since.format("%Y-%m-%d %H:%M:%S UTC"));
    }
    if let Some(until) = args.until {
        println!("Period end: {}", until.format("%Y-%m-%d %H:%M:%S UTC"));
    }
    if let Some(include_list) = &args.include {
        println!("Including only: {}", include_list.join(", "));
    }
    println!();

    let base_path = Path::new(&args.path);
    if !base_path.exists() {
        anyhow::bail!("Path does not exist: {}", args.path);
    }

    // Find all git repositories in the directory
    let mut repos = Vec::new();

    if let Some(include_list) = &args.include {
        // Only include specified repos
        for repo_name in include_list {
            let repo_path = base_path.join(repo_name);
            if repo_path.join(".git").exists() {
                repos.push(repo_name.clone());
            } else {
                eprintln!("Warning: {} is not a git repository or doesn't exist", repo_name);
            }
        }
    } else {
        // Scan directory for git repos
        for entry in std::fs::read_dir(base_path)? {
            let entry = entry?;
            let path = entry.path();
            if path.is_dir() && path.join(".git").exists() {
                if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                    repos.push(name.to_string());
                }
            }
        }
    }

    repos.sort();

    println!("Found {} git repositories\n", repos.len());

    let mut stats = Stats::default();
    stats.total_repos = repos.len();

    println!("Analyzing repositories...\n");
    let total_repos = repos.len();

    let mut repo_stats_list = Vec::new();

    for (idx, repo_name) in repos.iter().enumerate() {
        print!("  [{}/{}] Processing {}... ", idx + 1, total_repos, repo_name);
        io::stdout().flush().unwrap();

        let repo_path = base_path.join(repo_name);

        match get_local_repo_stats(&repo_path, args.since, args.until) {
            Ok(mut local_stats) => {
                local_stats.name = repo_name.clone();
                stats.total_commits += local_stats.commits;
                stats.total_additions += local_stats.additions;
                stats.total_deletions += local_stats.deletions;

                for contributor in &local_stats.contributors {
                    stats.contributors.insert(contributor.clone());
                }

                println!("done");
                repo_stats_list.push(local_stats);
            }
            Err(e) => {
                eprintln!("error: {}", e);
            }
        }
    }

    // Sort repos by commits descending
    repo_stats_list.sort_by(|a, b| b.commits.cmp(&a.commits));

    println!("\n=== Summary Statistics ===\n");
    println!("Repositories analyzed: {}", stats.total_repos);
    println!("Total commits:         {}", format_usize(stats.total_commits));
    println!("Total additions:       +{}", format_number(stats.total_additions));
    println!("Total deletions:       -{}", format_number(stats.total_deletions));
    println!("Net change:            {}", format_number(stats.total_additions - stats.total_deletions));
    println!("Unique contributors:   {}", stats.contributors.len());

    if stats.total_commits > 0 {
        println!("\nAverages:");
        println!("  Commits per repo:      {}", format_usize(stats.total_commits / stats.total_repos.max(1)));
        println!("  Lines per commit:      {}", format_number((stats.total_additions + stats.total_deletions) / stats.total_commits as i32));
    }

    println!("\n=== Repository Breakdown ===\n");
    println!("{:<30} {:>12} {:>12} {:>15} {:>15} {:>12} {:>12}",
             "Repository", "Commits", "Files", "Additions", "Deletions", "Net Change", "Contributors");
    println!("{}", "-".repeat(115));

    for repo in &repo_stats_list {
        let net_change = repo.additions - repo.deletions;
        println!("{:<30} {:>12} {:>12} {:>15} {:>15} {:>12} {:>12}",
                 &repo.name,
                 format_usize(repo.commits),
                 format_usize(repo.files_changed),
                 format!("+{}", format_number(repo.additions)),
                 format!("-{}", format_number(repo.deletions)),
                 format_number(net_change),
                 repo.contributors.len());
    }

    // Display top 10 files for each repo
    println!("\n=== Top Files Changed (by number of changes) ===\n");

    for repo in &repo_stats_list {
        println!("{}:", repo.name);
        println!("{}", "-".repeat(repo.name.len() + 1));

        // Sort files by number of changes
        let mut file_list: Vec<_> = repo.file_changes.iter().collect();
        file_list.sort_by(|a, b| b.1.changes.cmp(&a.1.changes));

        if file_list.is_empty() {
            println!("  No file changes recorded\n");
            continue;
        }

        println!("{:<60} {:>10} {:>15} {:>15}",
                 "File", "Changes", "Additions", "Deletions");
        println!("{}", "-".repeat(105));

        for (filename, stats) in file_list.iter().take(10) {
            let display_name = if filename.len() > 58 {
                format!("...{}", &filename[filename.len() - 55..])
            } else {
                filename.to_string()
            };

            println!("{:<60} {:>10} {:>15} {:>15}",
                     display_name,
                     format_usize(stats.changes),
                     format!("+{}", format_number(stats.additions)),
                     format!("-{}", format_number(stats.deletions)));
        }
        println!();
    }

    Ok(())
}
