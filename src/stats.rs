//! Turning commits into numbers for one period.
//!
//! Only counts and repo/file/commit details are kept: no per-person numbers.

use chrono::{DateTime, Datelike, NaiveDate, Timelike, Utc};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap, HashSet};

use crate::filters::{commit_type, is_generated};
use crate::git::{Commit, RepoLog};
use crate::identity::Identities;

#[derive(Debug, Clone)]
pub struct Period {
    pub label: String,
    pub start: DateTime<Utc>,
    /// Exclusive.
    pub end: DateTime<Utc>,
}

impl Period {
    pub fn contains(&self, t: DateTime<Utc>) -> bool {
        self.start <= t && t < self.end
    }
}

#[derive(Debug, Default, Serialize)]
pub struct PeriodStats {
    pub label: String,
    pub start: String,
    pub end: String,

    pub commits: u64,
    pub additions: u64,
    pub deletions: u64,
    pub net_lines: i64,
    /// Lines in lock files, minified, vendored and other generated files: left out of additions/deletions.
    pub generated_lines_skipped: u64,
    /// Commits over the bulk limits (imports, dumps, generated code): counted as commits, but not in lines or files.
    pub bulk_commits: Vec<CommitRow>,
    pub bulk_lines_skipped: u64,
    /// File changes summed over commits.
    pub files_changed: u64,
    /// Distinct files touched.
    pub unique_files: u64,
    pub avg_lines_per_commit: u64,
    pub median_lines_per_commit: u64,

    pub contributors: u64,
    /// People with no commits in any analysed repo before this period.
    pub new_contributors: u64,
    pub active_repos: u64,
    /// Production releases: the deploy repo's own release commits (a run of its release action,
    /// which ships what is pinned in k8s/prod).
    pub prod_releases: u64,
    /// App releases: release commits in the other repos, cut by semantic-release on merge to main.
    /// Their copies in the deploy repo (one-line pins in k8s/prod) are not counted again.
    pub app_releases: u64,
    pub automated_commits_skipped: u64,

    pub active_days: u64,
    pub longest_streak_days: u64,
    pub busiest_day: Option<DayCount>,
    pub busiest_month: Option<String>,
    pub busiest_weekday: Option<String>,
    pub peak_hour: Option<u32>,
    pub weekend_pct: f64,
    /// Commits before 08:00 or from 18:00, in the author's time zone.
    pub after_hours_pct: f64,

    pub monthly: Vec<MonthCount>,
    /// [Monday..Sunday][hour 0..23], author's time zone.
    pub weekday_hour: [[u64; 24]; 7],
    pub commit_types: BTreeMap<String, u64>,
    pub repos: Vec<RepoStats>,
    pub top_files: Vec<FileRow>,
    pub biggest_commits: Vec<CommitRow>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DayCount {
    pub date: NaiveDate,
    pub commits: u64,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct MonthCount {
    /// "2026-03"
    pub month: String,
    pub commits: u64,
    pub additions: u64,
    pub deletions: u64,
}

#[derive(Debug, Default, Serialize)]
pub struct RepoStats {
    pub name: String,
    pub commits: u64,
    pub additions: u64,
    pub deletions: u64,
    pub files_changed: u64,
    pub unique_files: u64,
    pub contributors: u64,
    pub top_files: Vec<FileRow>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct FileRow {
    pub repo: String,
    pub path: String,
    pub changes: u64,
    pub additions: u64,
    pub deletions: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct CommitRow {
    pub repo: String,
    pub hash: String,
    pub date: NaiveDate,
    pub subject: String,
    pub additions: u64,
    pub deletions: u64,
}

pub const WEEKDAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const TOP_N: usize = 10;

pub struct Rules {
    /// Extra path fragments that count as generated.
    pub generated: Vec<String>,
    /// A commit adding more lines than this is a bulk import.
    pub bulk_lines: u64,
    /// So is a commit changing more files than this.
    pub bulk_files: usize,
    /// The repo whose own release commits are production releases.
    pub prod_repo: String,
}

pub fn compute(period: &Period, repos: &[(String, RepoLog)], ids: &Identities, rules: &Rules) -> PeriodStats {
    let mut s = PeriodStats {
        label: period.label.clone(),
        start: period.start.to_rfc3339(),
        end: period.end.to_rfc3339(),
        ..Default::default()
    };

    // Who had committed anywhere before this period.
    let mut earlier: HashSet<usize> = HashSet::new();
    for (_, log) in repos {
        earlier.extend(log.earlier_authors.iter().map(|(n, e)| ids.id(n, e)));
        for c in &log.commits {
            if c.time.with_timezone(&Utc) < period.start && !c.is_bot() {
                earlier.insert(ids.id(&c.name, &c.email));
            }
        }
    }

    let mut contributors = HashSet::new();
    let mut days: BTreeMap<NaiveDate, u64> = BTreeMap::new();
    let mut monthly: BTreeMap<String, MonthCount> = month_range(period).into_iter().map(|m| (m.clone(), MonthCount { month: m, ..Default::default() })).collect();
    let mut sizes = Vec::new();
    let mut all_files = Vec::new();
    let mut all_commits = Vec::new();
    let (mut weekend, mut after_hours) = (0u64, 0u64);

    for (repo_name, log) in repos {
        let mut r = RepoStats { name: repo_name.clone(), ..Default::default() };
        let mut repo_people = HashSet::new();
        let mut files: HashMap<&str, FileRow> = HashMap::new();

        for c in log.commits.iter().filter(|c| period.contains(c.time.with_timezone(&Utc))) {
            if c.subject.trim_start().to_lowercase().starts_with("chore(release)") {
                if !repo_name.eq_ignore_ascii_case(&rules.prod_repo) {
                    s.app_releases += 1;
                } else if c.files.iter().any(|f| f.path == "package.json" || f.path == "CHANGELOG.md") {
                    // The deploy repo's own release bumps its version; an app's pin only touches k8s/prod.
                    s.prod_releases += 1;
                }
            }
            if c.is_bot() {
                s.automated_commits_skipped += 1;
                continue;
            }
            let person = ids.id(&c.name, &c.email);
            contributors.insert(person);
            repo_people.insert(person);

            let local = c.time;
            let (written, generated): (Vec<_>, Vec<_>) = c.files.iter().partition(|f| !f.binary && !is_generated(&f.path, &rules.generated));
            s.generated_lines_skipped += generated.iter().map(|f| f.additions + f.deletions).sum::<u64>();
            let mut add: u64 = written.iter().map(|f| f.additions).sum();
            let mut del: u64 = written.iter().map(|f| f.deletions).sum();
            let row = CommitRow {
                repo: repo_name.clone(),
                hash: c.hash.chars().take(10).collect(),
                date: local.date_naive(),
                subject: c.subject.clone(),
                additions: add,
                deletions: del,
            };
            if is_bulk(c, add, del, written.len(), rules) {
                s.bulk_lines_skipped += add + del;
                s.bulk_commits.push(row);
                (add, del) = (0, 0);
            } else {
                for f in written {
                    r.files_changed += 1;
                    let file = files.entry(&f.path).or_insert_with(|| FileRow { repo: repo_name.clone(), path: f.path.clone(), ..Default::default() });
                    file.changes += 1;
                    file.additions += f.additions;
                    file.deletions += f.deletions;
                }
                sizes.push(add + del);
                all_commits.push(row);
            }
            r.commits += 1;
            r.additions += add;
            r.deletions += del;

            let weekday = local.weekday().num_days_from_monday() as usize;
            let hour = local.hour();
            s.weekday_hour[weekday][hour as usize] += 1;
            weekend += u64::from(weekday >= 5);
            after_hours += u64::from(!(8..18).contains(&hour));
            *days.entry(local.date_naive()).or_default() += 1;
            let month = monthly.entry(local.format("%Y-%m").to_string()).or_insert_with_key(|m| MonthCount { month: m.clone(), ..Default::default() });
            month.commits += 1;
            month.additions += add;
            month.deletions += del;
            *s.commit_types.entry(commit_type(&c.subject).to_string()).or_default() += 1;
        }

        if r.commits == 0 {
            continue;
        }
        r.contributors = repo_people.len() as u64;
        r.unique_files = files.len() as u64;
        let mut files: Vec<FileRow> = files.into_values().collect();
        sort_files(&mut files);
        r.top_files = files.iter().take(TOP_N).cloned().collect();
        all_files.extend(files);

        s.commits += r.commits;
        s.additions += r.additions;
        s.deletions += r.deletions;
        s.files_changed += r.files_changed;
        s.unique_files += r.unique_files;
        s.repos.push(r);
    }

    s.repos.sort_by(|a, b| b.commits.cmp(&a.commits).then_with(|| a.name.cmp(&b.name)));
    s.active_repos = s.repos.len() as u64;
    s.net_lines = s.additions as i64 - s.deletions as i64;
    s.contributors = contributors.len() as u64;
    s.new_contributors = contributors.difference(&earlier).count() as u64;

    if !sizes.is_empty() {
        s.avg_lines_per_commit = (s.additions + s.deletions) / sizes.len() as u64;
        sizes.sort_unstable();
        s.median_lines_per_commit = sizes[sizes.len() / 2];
    }
    s.bulk_commits.sort_by_key(|c| std::cmp::Reverse(c.additions));
    if s.commits > 0 {
        s.weekend_pct = pct(weekend, s.commits);
        s.after_hours_pct = pct(after_hours, s.commits);
    }

    s.active_days = days.len() as u64;
    s.longest_streak_days = longest_streak(days.keys().copied());
    s.busiest_day = days.iter().max_by(|a, b| a.1.cmp(b.1).then(b.0.cmp(a.0))).map(|(d, n)| DayCount { date: *d, commits: *n });
    s.monthly = monthly.into_values().collect();
    s.busiest_month = s.monthly.iter().filter(|m| m.commits > 0).max_by(|a, b| a.commits.cmp(&b.commits).then(b.month.cmp(&a.month))).map(|m| m.month.clone());
    let by_weekday: Vec<u64> = s.weekday_hour.iter().map(|h| h.iter().sum()).collect();
    let by_hour: Vec<u64> = (0..24).map(|h| s.weekday_hour.iter().map(|d| d[h]).sum()).collect();
    if s.commits > 0 {
        s.busiest_weekday = Some(WEEKDAYS[argmax(&by_weekday)].to_string());
        s.peak_hour = Some(argmax(&by_hour) as u32);
    }

    sort_files(&mut all_files);
    all_files.truncate(TOP_N);
    s.top_files = all_files;
    all_commits.sort_by(|a, b| (b.additions + b.deletions).cmp(&(a.additions + a.deletions)));
    all_commits.truncate(TOP_N);
    s.biggest_commits = all_commits;
    s
}

/// A bulk import or dump: counted as a commit, not as lines. Reverting a bulk commit is bulk too,
/// so the two cancel out instead of skewing removed lines.
fn is_bulk(c: &Commit, additions: u64, deletions: u64, files: usize, rules: &Rules) -> bool {
    let is_revert = c.subject.trim_start().starts_with("Revert \"");
    additions > rules.bulk_lines || files > rules.bulk_files || (is_revert && deletions > rules.bulk_lines)
}

/// The (added, removed) lines a commit counts for: written files only, and nothing for a bulk commit.
pub fn counted_lines(c: &Commit, rules: &Rules) -> (u64, u64) {
    let written: Vec<_> = c.files.iter().filter(|f| !f.binary && !is_generated(&f.path, &rules.generated)).collect();
    let add = written.iter().map(|f| f.additions).sum();
    let del = written.iter().map(|f| f.deletions).sum();
    if is_bulk(c, add, del, written.len(), rules) { (0, 0) } else { (add, del) }
}

fn sort_files(files: &mut [FileRow]) {
    files.sort_by(|a, b| b.changes.cmp(&a.changes).then((b.additions + b.deletions).cmp(&(a.additions + a.deletions))).then_with(|| a.path.cmp(&b.path)));
}

pub fn pct(part: u64, whole: u64) -> f64 {
    (1000.0 * part as f64 / whole as f64).round() / 10.0
}

pub fn argmax(values: &[u64]) -> usize {
    values.iter().enumerate().max_by(|a, b| a.1.cmp(b.1).then(b.0.cmp(&a.0))).map_or(0, |(i, _)| i)
}

/// "YYYY-MM" for every month the period touches.
fn month_range(period: &Period) -> Vec<String> {
    let last = period.end - chrono::Duration::seconds(1);
    let (mut y, mut m) = (period.start.year(), period.start.month());
    let mut months = Vec::new();
    while (y, m) <= (last.year(), last.month()) {
        months.push(format!("{y:04}-{m:02}"));
        (y, m) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
    }
    months
}

pub fn longest_streak(sorted_days: impl Iterator<Item = NaiveDate>) -> u64 {
    let (mut best, mut current, mut prev): (u64, u64, Option<NaiveDate>) = (0, 0, None);
    for day in sorted_days {
        current = match prev {
            Some(p) if p.succ_opt() == Some(day) => current + 1,
            _ => 1,
        };
        best = best.max(current);
        prev = Some(day);
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::FileChange;
    use chrono::{DateTime, TimeZone};

    fn commit(name: &str, email: &str, time: &str, subject: &str, files: &[(&str, u64, u64)]) -> Commit {
        Commit {
            hash: "0123456789abcdef".into(),
            name: name.into(),
            email: email.into(),
            time: DateTime::parse_from_rfc3339(time).unwrap(),
            subject: subject.into(),
            files: files.iter().map(|(p, a, d)| FileChange { path: p.to_string(), additions: *a, deletions: *d, binary: false }).collect(),
        }
    }

    #[test]
    fn computes_period() {
        let log = RepoLog {
            commits: vec![
                commit("Old Timer", "old@x.org", "2025-06-01T10:00:00Z", "feat: last year", &[("a.py", 5, 0)]),
                commit("Old Timer", "old@x.org", "2026-01-05T10:00:00+02:00", "feat: a", &[("a.py", 10, 2), ("package-lock.json", 900, 0)]),
                commit("Old Timer", "old@x.org", "2026-01-06T21:00:00+02:00", "fix: b", &[("a.py", 1, 1)]),
                commit("New Person", "new@x.org", "2026-01-10T09:00:00Z", "docs: c", &[("README.md", 3, 0)]),
                commit("New Person", "new@x.org", "2026-01-12T09:00:00Z", "feat: import", &[("data.py", 500, 0)]),
                commit("New Person", "new@x.org", "2026-01-12T10:00:00Z", "Revert \"feat: import\"", &[("data.py", 0, 500)]),
                commit("New Person", "new@x.org", "2026-01-12T11:00:00Z", "chore: remove old module", &[("old.py", 0, 300)]),
                commit("Jane", "j@x.org", "2026-01-11T09:00:00Z", "chore(release): 1.0.0 [skip ci]", &[("CHANGELOG.md", 50, 0)]),
            ],
            earlier_authors: vec![],
            shallow_since: None,
        };
        let deploy = RepoLog {
            commits: vec![
                commit("Jane", "j@x.org", "2026-01-20T09:00:00Z", "chore(release): 7.1.0 [skip ci]", &[("CHANGELOG.md", 8, 0), ("package.json", 1, 1)]),
                commit("Jane", "j@x.org", "2026-01-20T10:00:00Z", "chore(release): 3.2.0 [skip ci]", &[("k8s/prod/kustomization.yaml", 1, 1)]),
            ],
            earlier_authors: vec![],
            shallow_since: None,
        };
        let repos = vec![("portal".to_string(), log), ("deploy".to_string(), deploy)];
        let mut ids = Identities::default();
        for c in &repos[0].1.commits {
            ids.add(&c.name, &c.email);
        }
        let period = Period {
            label: "2026".into(),
            start: Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap(),
            end: Utc.with_ymd_and_hms(2026, 3, 1, 0, 0, 0).unwrap(),
        };
        let s = compute(&period, &repos, &ids, &Rules { generated: vec![], bulk_lines: 100, bulk_files: 1000, prod_repo: "deploy".into() });
        assert_eq!(s.commits, 6);
        assert_eq!(s.bulk_commits.len(), 2);
        assert_eq!(s.bulk_lines_skipped, 1000);
        assert_eq!((s.additions, s.deletions), (14, 303));
        assert_eq!(s.median_lines_per_commit, 12);
        assert_eq!(s.generated_lines_skipped, 900);
        assert_eq!(s.contributors, 2);
        assert_eq!(s.new_contributors, 1);
        assert_eq!((s.prod_releases, s.app_releases), (1, 1));
        assert_eq!(s.automated_commits_skipped, 3);
        assert_eq!(s.active_days, 4);
        assert_eq!(s.longest_streak_days, 2);
        assert_eq!(s.monthly.len(), 2);
        assert_eq!(s.monthly[1].commits, 0);
        assert_eq!(s.weekend_pct, 16.7); // 2026-01-10 is a Saturday
        assert_eq!(s.after_hours_pct, 16.7);
        assert_eq!(s.top_files[0].path, "a.py");
        assert_eq!(s.top_files[0].changes, 2);
        assert_eq!(s.biggest_commits[0].subject, "chore: remove old module");
        assert_eq!(s.commit_types["feat"], 2);
        assert_eq!(s.commit_types["revert"], 1);
    }
}
