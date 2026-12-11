//! The terminal report.

use crate::discover::{Repo, Skipped};
use crate::people::Person;
use crate::stats::PeriodStats;

pub fn num(n: impl Into<i128>) -> String {
    let n: i128 = n.into();
    let digits = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    if n < 0 { format!("-{out}") } else { out }
}

fn change(cur: f64, prev: f64) -> String {
    if prev == 0.0 {
        return if cur == 0.0 { "".into() } else { "new".into() };
    }
    format!("{:+.1}%", 100.0 * (cur - prev) / prev)
}

fn heading(title: &str) {
    println!("\n{title}\n{}", "─".repeat(title.chars().count()));
}

pub fn print(cur: &PeriodStats, prev: &PeriodStats, repos: &[Repo], skipped: &[Skipped]) {
    println!("\n=== Git Wrapped: {} ===", cur.label);
    println!("{} repos analysed, {} with commits in {}.", repos.len(), cur.active_repos, cur.label);
    if cur.label.contains("(to ") {
        println!("The year isn't over: it is compared with the same part of last year.");
    }

    heading("The numbers");
    let w = cur.label.len().max(prev.label.len()).max(12);
    println!("{:<26} {:>w$} {:>w$} {:>9}", "", cur.label, prev.label, "change");
    let row = |label: &str, c: String, p: String, cv: f64, pv: f64| {
        println!("{label:<26} {c:>w$} {p:>w$} {:>9}", change(cv, pv));
    };
    let count = |label: &str, c: u64, p: u64| row(label, num(c), num(p), c as f64, p as f64);
    count("Commits", cur.commits, prev.commits);
    count("Lines added", cur.additions, prev.additions);
    count("Lines removed", cur.deletions, prev.deletions);
    row("Net lines", num(cur.net_lines), num(prev.net_lines), cur.net_lines as f64, prev.net_lines as f64);
    count("Files changed", cur.files_changed, prev.files_changed);
    count("Distinct files touched", cur.unique_files, prev.unique_files);
    count("Contributors", cur.contributors, prev.contributors);
    count("New contributors", cur.new_contributors, prev.new_contributors);
    count("Active repos", cur.active_repos, prev.active_repos);
    count("Prod releases", cur.prod_releases, prev.prod_releases);
    count("App releases", cur.app_releases, prev.app_releases);
    count("Days with commits", cur.active_days, prev.active_days);
    count("Longest daily streak", cur.longest_streak_days, prev.longest_streak_days);
    count("Avg lines per commit", cur.avg_lines_per_commit, prev.avg_lines_per_commit);
    count("Median lines per commit", cur.median_lines_per_commit, prev.median_lines_per_commit);
    let share = |label: &str, c: f64, p: f64| println!("{label:<26} {:>w$} {:>w$} {:>9}", format!("{c:.1}%"), format!("{p:.1}%"), format!("{:+.1}pt", c - p));
    share("Weekend commits", cur.weekend_pct, prev.weekend_pct);
    share("After-hours commits", cur.after_hours_pct, prev.after_hours_pct);
    println!("\nNot counted:");
    println!("  {} automated commits (CI, releases, image bumps, bots, copies from other repos)", num(cur.automated_commits_skipped));
    println!("  {} lines in lock files, generated, vendored and image files", num(cur.generated_lines_skipped));
    println!("  {} lines in {} bulk commits (over --bulk-lines or --bulk-files); the commits themselves do count", num(cur.bulk_lines_skipped), cur.bulk_commits.len());

    heading("Highlights");
    if let Some(d) = &cur.busiest_day {
        println!("Busiest day:      {} ({}), {} commits", d.date.format("%A %-d %B"), d.date, d.commits);
    }
    if let Some(m) = &cur.busiest_month {
        let commits = cur.monthly.iter().find(|x| &x.month == m).map_or(0, |x| x.commits);
        println!("Busiest month:    {m}, {} commits", num(commits));
    }
    if let (Some(day), Some(hour)) = (&cur.busiest_weekday, cur.peak_hour) {
        println!("Favourite day:    {day}s; peak hour {hour:02}:00–{:02}:00", (hour + 1) % 24);
    }
    if let Some(top) = cur.repos.first() {
        println!("Busiest repo:     {} ({} commits)", top.name, num(top.commits));
    }
    if let Some(f) = cur.top_files.first() {
        println!("Most-changed file: {}/{} ({} commits)", f.repo, f.path, num(f.changes));
    }

    heading("Commits by month");
    let max = cur.monthly.iter().chain(&prev.monthly).map(|m| m.commits).max().unwrap_or(0).max(1);
    for (i, m) in cur.monthly.iter().enumerate() {
        let before = prev.monthly.get(i).map_or(0, |p| p.commits);
        println!("{}  {:<40} {:>6}   (last year {:>6})", m.month, "█".repeat((40 * m.commits / max) as usize), num(m.commits), num(before));
    }

    heading("Commit types");
    let mut types: Vec<_> = cur.commit_types.iter().collect();
    types.sort_by(|a, b| b.1.cmp(a.1));
    for (t, n) in types {
        let p = *prev.commit_types.get(t).unwrap_or(&0);
        println!("{t:<10} {:>7}  {:>5.1}%   (last year {:>6})", num(*n), 100.0 * *n as f64 / cur.commits.max(1) as f64, num(p));
    }

    heading("Repositories");
    println!("{:<38} {:>8} {:>10} {:>12} {:>12} {:>7} {:>9}", "Repository", "Commits", "Last year", "Added", "Removed", "People", "Change");
    for r in &cur.repos {
        let before = prev.repos.iter().find(|p| p.name == r.name).map_or(0, |p| p.commits);
        println!(
            "{:<38} {:>8} {:>10} {:>12} {:>12} {:>7} {:>9}",
            r.name, num(r.commits), num(before), format!("+{}", num(r.additions)), format!("-{}", num(r.deletions)), r.contributors,
            change(r.commits as f64, before as f64)
        );
    }
    for p in prev.repos.iter().filter(|p| !cur.repos.iter().any(|r| r.name == p.name)) {
        println!("{:<38} {:>8} {:>10}", p.name, 0, num(p.commits));
    }

    heading("Most-changed files");
    for f in &cur.top_files {
        println!("{:>5} commits  {:>9} {:>9}  {}/{}", num(f.changes), format!("+{}", num(f.additions)), format!("-{}", num(f.deletions)), f.repo, f.path);
    }

    heading("Biggest commits");
    for c in &cur.biggest_commits {
        let subject: String = c.subject.chars().take(70).collect();
        println!("{:>9} {:>9}  {} {} {}  {}", format!("+{}", num(c.additions)), format!("-{}", num(c.deletions)), c.date, c.repo, c.hash, subject);
    }

    if !cur.bulk_commits.is_empty() {
        heading("Bulk commits (lines not counted)");
        for c in &cur.bulk_commits {
            let subject: String = c.subject.chars().take(70).collect();
            println!("{:>10} {:>9}  {} {} {}  {}", format!("+{}", num(c.additions)), format!("-{}", num(c.deletions)), c.date, c.repo, c.hash, subject);
        }
    }

    print_repos(repos, skipped);
}

pub fn print_people(people: &[Person], cur: &str, prev: &str) {
    heading(&format!("People ({cur}; not written to the JSON)"));
    println!(
        "{:<26} {:>7} {:>7} {:>10} {:>10} {:>5} {:>5} {:>6}  {:<26} {:>4} {:>5} {:>7} {:>7}  {}",
        "Person", "Commits", prev.split(' ').next().unwrap_or(prev), "Added", "Removed", "Repos", "Days", "Streak", "Top repo", "Day", "Peak", "After h", "Weekend", "Active"
    );
    for p in people {
        let name: String = p.name.chars().take(26).collect();
        if p.commits == 0 {
            println!("{name:<26} {:>7} {:>7}  (no commits this period)", 0, num(p.previous_commits));
            continue;
        }
        let top: String = format!("{} ({})", p.top_repo, p.top_repo_commits).chars().take(26).collect();
        let active = match (p.first, p.last) {
            (Some(f), Some(l)) => format!("{} – {}", f.format("%-d %b"), l.format("%-d %b")),
            _ => String::new(),
        };
        println!(
            "{name:<26} {:>7} {:>7} {:>10} {:>10} {:>5} {:>5} {:>6}  {top:<26} {:>4} {:>5} {:>6.0}% {:>6.0}%  {active}",
            num(p.commits), num(p.previous_commits), format!("+{}", num(p.additions)), format!("-{}", num(p.deletions)),
            p.repos, p.active_days, p.longest_streak_days, p.busiest_weekday, format!("{:02}h", p.peak_hour), p.after_hours_pct, p.weekend_pct
        );
    }
}

pub fn print_repos(repos: &[Repo], skipped: &[Skipped]) {
    heading("Repos analysed");
    for r in repos {
        let extra = if r.clones.len() > 1 { format!(" (+{} more clones)", r.clones.len() - 1) } else { String::new() };
        println!("{:<38} {:<16} {}{extra}", r.name, r.branch, r.path.display());
    }
    if !skipped.is_empty() {
        heading("Clones skipped");
        for s in skipped {
            println!("{:<60} {}", s.path.display(), s.reason);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_numbers() {
        assert_eq!(num(0u64), "0");
        assert_eq!(num(999u64), "999");
        assert_eq!(num(1000u64), "1,000");
        assert_eq!(num(1234567u64), "1,234,567");
        assert_eq!(num(-1234i64), "-1,234");
    }
}
