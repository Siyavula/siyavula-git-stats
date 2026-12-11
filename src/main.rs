mod discover;
mod filters;
mod git;
mod identity;
mod people;
mod report;
mod stats;

use anyhow::{Context, Result, bail};
use chrono::{DateTime, Datelike, Months, TimeZone, Utc};
use clap::Parser;
use serde::Serialize;
use std::path::PathBuf;

use discover::{Repo, Skipped};
use git::RepoLog;
use identity::Identities;
use stats::{Period, PeriodStats, Rules};

/// Repos left out unless named in --include: monassis-templates (template content published
/// by the CMS, "Pushed template #N to live."), siyavula.research, screenshot_diff (screenshot uploads) and
/// siyavula.models (deprecated and moved into siyavula.portal; its only local clone is a stale shallow copy).
const EXCLUDED_BY_DEFAULT: &[&str] = &["monassis-templates", "siyavula.research", "screenshot_diff", "siyavula.models"];

#[derive(Parser, Debug)]
#[command(author, version, about = "Year-in-review numbers for every git repo under a folder")]
struct Args {
    /// Folder to search for git clones (nested clones included)
    #[arg(short, long, default_value = ".")]
    path: PathBuf,

    /// Year to report on, compared with the year before [default: this year]
    #[arg(short, long, conflicts_with_all = ["since", "until"])]
    year: Option<i32>,

    /// Custom period start (RFC 3339, e.g. 2026-01-01T00:00:00Z); compared with the same length of time before it
    #[arg(long, requires = "until")]
    since: Option<DateTime<Utc>>,

    /// Custom period end, exclusive
    #[arg(long, requires = "since")]
    until: Option<DateTime<Utc>>,

    /// GitHub organisation to count; clones of other owners' repos are skipped. "" counts every GitHub repo
    #[arg(long, default_value = "Siyavula")]
    org: String,

    /// Only these repos (GitHub names, comma-separated)
    #[arg(short, long, value_delimiter = ',')]
    include: Vec<String>,

    /// Leave out these repos (GitHub names, comma-separated). monassis-templates, siyavula.research, screenshot_diff and siyavula.models are always left out unless --include names them
    #[arg(short = 'x', long, value_delimiter = ',')]
    exclude: Vec<String>,

    /// More path fragments to treat as generated, comma-separated (lock files, minified and vendored files already are)
    #[arg(long, value_delimiter = ',')]
    generated: Vec<String>,

    /// A commit adding more lines than this is treated as a bulk import: counted as a commit, left out of line counts
    #[arg(long, default_value_t = 20_000)]
    bulk_lines: u64,

    /// Likewise for a commit changing more files than this
    #[arg(long, default_value_t = 1_000)]
    bulk_files: usize,

    /// The repo whose own release commits are production releases (other repos' release commits are app releases)
    #[arg(long, default_value = "deploy")]
    prod_repo: String,

    /// Run `git fetch origin` in each clone first, so origin/main is current
    #[arg(long)]
    fetch: bool,

    /// Also write every number to this JSON file
    #[arg(long)]
    json: Option<PathBuf>,

    /// Also print numbers per person (terminal only, never written to --json)
    #[arg(long)]
    people: bool,

    /// List the repos that would be analysed and stop
    #[arg(long)]
    list_repos: bool,
}

#[derive(Serialize)]
struct JsonReport<'a> {
    generated_at: String,
    scan_root: PathBuf,
    org: &'a str,
    repos: &'a [Repo],
    skipped: &'a [Skipped],
    current: &'a PeriodStats,
    previous: &'a PeriodStats,
}

fn periods(args: &Args, now: DateTime<Utc>) -> Result<(Period, Period)> {
    if let (Some(since), Some(until)) = (args.since, args.until) {
        if until <= since {
            bail!("--until must be after --since");
        }
        let fmt = |t: DateTime<Utc>| t.format("%Y-%m-%d").to_string();
        let prev_start = since - (until - since);
        return Ok((
            Period { label: format!("{}..{}", fmt(since), fmt(until)), start: since, end: until },
            Period { label: format!("{}..{}", fmt(prev_start), fmt(since)), start: prev_start, end: since },
        ));
    }
    let year = args.year.unwrap_or(now.year());
    let start = Utc.with_ymd_and_hms(year, 1, 1, 0, 0, 0).single().context("invalid --year")?;
    let year_end = Utc.with_ymd_and_hms(year + 1, 1, 1, 0, 0, 0).single().context("invalid --year")?;
    if start >= now {
        bail!("{year} hasn't started yet");
    }
    // A year still in progress is compared with the same stretch of the year before.
    let end = year_end.min(now);
    let suffix = if end < year_end { format!(" (to {})", end.format("%-d %b")) } else { String::new() };
    let year_ago = |t: DateTime<Utc>| t.checked_sub_months(Months::new(12)).context("date out of range");
    Ok((
        Period { label: format!("{year}{suffix}"), start, end },
        Period { label: format!("{}{suffix}", year - 1), start: year_ago(start)?, end: year_ago(end)? },
    ))
}

fn main() -> Result<()> {
    let args = Args::parse();
    if !args.path.is_dir() {
        bail!("not a folder: {}", args.path.display());
    }
    let (current, previous) = periods(&args, Utc::now())?;

    eprintln!("Looking for git clones under {}…", args.path.display());
    let clones = discover::find_clones(&args.path);
    let (repos, skipped) = discover::group_repos(&clones, &args.org)?;
    for name in &args.include {
        if !repos.iter().any(|r| matches(std::slice::from_ref(name), r)) {
            eprintln!("Warning: --include {name}: no such repo found");
        }
    }
    let mut repos = select(repos, &args);
    if repos.is_empty() {
        bail!("no repos to analyse");
    }

    if args.fetch {
        // Fetch every clone of the chosen repos, then choose clone and branch again with the new refs.
        let clones: Vec<PathBuf> = repos.iter().flat_map(|r| r.clones.clone()).collect();
        eprintln!("Fetching origin in {} clones…", clones.len());
        let failed = std::sync::Mutex::new(Vec::new());
        std::thread::scope(|s| {
            for dir in &clones {
                let failed = &failed;
                s.spawn(move || {
                    if let Err(e) = git::git_out(dir, &["fetch", "--quiet", "origin"]) {
                        failed.lock().unwrap().push(format!("  fetch failed in {}: {e:#}", dir.display()));
                    }
                });
            }
        });
        for line in failed.into_inner().unwrap() {
            eprintln!("{line}");
        }
        repos = select(discover::group_repos(&clones, &args.org)?.0, &args);
    }

    if args.list_repos {
        report::print_repos(&repos, &skipped);
        return Ok(());
    }

    eprintln!("Reading {} repos ({} to {})…", repos.len(), previous.start.date_naive(), current.end.date_naive());
    let done = std::sync::atomic::AtomicUsize::new(0);
    let logs: Vec<(String, RepoLog)> = std::thread::scope(|s| {
        let handles: Vec<_> = repos
            .iter()
            .map(|r| {
                let done = &done;
                let total = repos.len();
                (r, s.spawn(move || {
                    let log = git::read_repo(&r.path, &r.git_ref, previous.start, current.end);
                    let n = done.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
                    match &log {
                        Ok(l) => eprintln!("  [{n:>2}/{total}] {} ({} commits)", r.name, l.commits.len()),
                        Err(_) => eprintln!("  [{n:>2}/{total}] {} failed", r.name),
                    }
                    log
                }))
            })
            .collect();
        handles
            .into_iter()
            .filter_map(|(r, h)| match h.join().expect("git reader panicked") {
                Ok(log) => Some((r.name.clone(), log)),
                Err(e) => {
                    eprintln!("Warning: skipping {}: {e:#}", r.name);
                    None
                }
            })
            .collect()
    });

    let mut ids = Identities::default();
    for (_, log) in &logs {
        for (name, email) in &log.earlier_authors {
            ids.add(name, email);
        }
        for c in log.commits.iter().filter(|c| !c.is_bot()) {
            ids.add(&c.name, &c.email);
        }
    }

    let rules = Rules { generated: args.generated.clone(), bulk_lines: args.bulk_lines, bulk_files: args.bulk_files, prod_repo: args.prod_repo.clone() };
    let cur = stats::compute(&current, &logs, &ids, &rules);
    let prev = stats::compute(&previous, &logs, &ids, &rules);
    report::print(&cur, &prev, &repos, &skipped);
    if args.people {
        report::print_people(&people::compute(&current, &previous, &logs, &ids, &rules), &cur.label, &prev.label);
    }
    for (name, log) in &logs {
        if let (Some(since), Some(r)) = (log.shallow_since, repos.iter().find(|r| &r.name == name)) {
            eprintln!(
                "\nWarning: {name} is a shallow clone with no history before {}, so its numbers are incomplete. Run `git fetch --unshallow` in {} to fix.",
                since.date_naive(),
                r.path.display()
            );
        }
    }

    if let Some(path) = &args.json {
        let out = JsonReport {
            generated_at: Utc::now().to_rfc3339(),
            scan_root: args.path.canonicalize().unwrap_or(args.path.clone()),
            org: &args.org,
            repos: &repos,
            skipped: &skipped,
            current: &cur,
            previous: &prev,
        };
        std::fs::write(path, serde_json::to_string_pretty(&out)?).with_context(|| format!("writing {}", path.display()))?;
        eprintln!("\nWrote {}", path.display());
    }
    Ok(())
}

fn matches(names: &[String], r: &Repo) -> bool {
    names.iter().any(|n| n.eq_ignore_ascii_case(&r.name) || n.eq_ignore_ascii_case(&r.full_name))
}

/// Applies --include, --exclude and the default exclusions.
fn select(mut repos: Vec<Repo>, args: &Args) -> Vec<Repo> {
    let default_excluded: Vec<String> = EXCLUDED_BY_DEFAULT.iter().map(|s| s.to_string()).collect();
    repos.retain(|r| {
        (args.include.is_empty() || matches(&args.include, r))
            && !matches(&args.exclude, r)
            && (matches(&args.include, r) || !matches(&default_excluded, r))
    });
    repos
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(extra: &[&str]) -> Args {
        Args::parse_from([&["stats"], extra].concat())
    }

    #[test]
    fn year_in_progress_compares_like_for_like() {
        let now = Utc.with_ymd_and_hms(2026, 12, 11, 12, 0, 0).unwrap();
        let (cur, prev) = periods(&args(&[]), now).unwrap();
        assert_eq!(cur.label, "2026 (to 11 Dec)");
        assert_eq!(prev.label, "2025 (to 11 Dec)");
        assert_eq!(prev.start, Utc.with_ymd_and_hms(2025, 1, 1, 0, 0, 0).unwrap());
        assert_eq!(prev.end, Utc.with_ymd_and_hms(2025, 12, 11, 12, 0, 0).unwrap());
    }

    #[test]
    fn past_year_is_whole() {
        let now = Utc.with_ymd_and_hms(2026, 12, 11, 12, 0, 0).unwrap();
        let (cur, prev) = periods(&args(&["--year", "2025"]), now).unwrap();
        assert_eq!(cur.label, "2025");
        assert_eq!(cur.end, Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap());
        assert_eq!(prev.label, "2024");
    }
}
