//! Per-person numbers, for the terminal only (`--people`). They are never written to the JSON,
//! so the file stays safe to share.

use chrono::{Datelike, NaiveDate, Timelike, Utc};
use std::collections::{BTreeSet, HashMap, HashSet};

use crate::git::RepoLog;
use crate::identity::Identities;
use crate::stats::{Period, Rules, WEEKDAYS, argmax, counted_lines, longest_streak, pct};

#[derive(Debug, Default)]
pub struct Person {
    /// The name this person committed under most often.
    pub name: String,
    pub commits: u64,
    pub previous_commits: u64,
    pub additions: u64,
    pub deletions: u64,
    pub repos: usize,
    pub top_repo: String,
    pub top_repo_commits: u64,
    pub active_days: u64,
    pub longest_streak_days: u64,
    pub busiest_weekday: String,
    pub peak_hour: u32,
    pub weekend_pct: f64,
    pub after_hours_pct: f64,
    pub first: Option<NaiveDate>,
    pub last: Option<NaiveDate>,
}

#[derive(Default)]
struct Acc {
    names: HashMap<String, u64>,
    commits: u64,
    previous_commits: u64,
    additions: u64,
    deletions: u64,
    repos: HashMap<String, u64>,
    days: BTreeSet<NaiveDate>,
    weekdays: [u64; 7],
    hours: [u64; 24],
    weekend: u64,
    after_hours: u64,
}

/// Everyone with a commit in `current` or `previous`, busiest this period first.
pub fn compute(current: &Period, previous: &Period, repos: &[(String, RepoLog)], ids: &Identities, rules: &Rules) -> Vec<Person> {
    let mut people: HashMap<usize, Acc> = HashMap::new();
    for (repo, log) in repos {
        for c in log.commits.iter().filter(|c| !c.is_bot()) {
            let t = c.time.with_timezone(&Utc);
            let (in_current, in_previous) = (current.contains(t), previous.contains(t));
            if !in_current && !in_previous {
                continue;
            }
            let acc = people.entry(ids.id(&c.name, &c.email)).or_default();
            *acc.names.entry(c.name.clone()).or_default() += 1;
            if in_previous {
                acc.previous_commits += 1;
                continue;
            }
            let (add, del) = counted_lines(c, rules);
            acc.commits += 1;
            acc.additions += add;
            acc.deletions += del;
            *acc.repos.entry(repo.clone()).or_default() += 1;
            acc.days.insert(c.time.date_naive());
            let weekday = c.time.weekday().num_days_from_monday() as usize;
            let hour = c.time.hour();
            acc.weekdays[weekday] += 1;
            acc.hours[hour as usize] += 1;
            acc.weekend += u64::from(weekday >= 5);
            acc.after_hours += u64::from(!(8..18).contains(&hour));
        }
    }

    let mut out: Vec<Person> = people
        .into_values()
        .map(|a| {
            let name = a.names.iter().max_by(|x, y| x.1.cmp(y.1).then(y.0.cmp(x.0))).map(|(n, _)| n.clone()).unwrap_or_default();
            let (top_repo, top_repo_commits) =
                a.repos.iter().max_by(|x, y| x.1.cmp(y.1).then(y.0.cmp(x.0))).map(|(r, n)| (r.clone(), *n)).unwrap_or_default();
            Person {
                name,
                commits: a.commits,
                previous_commits: a.previous_commits,
                additions: a.additions,
                deletions: a.deletions,
                repos: a.repos.len(),
                top_repo,
                top_repo_commits,
                active_days: a.days.len() as u64,
                longest_streak_days: longest_streak(a.days.iter().copied()),
                busiest_weekday: if a.commits > 0 { WEEKDAYS[argmax(&a.weekdays)][..3].to_string() } else { String::new() },
                peak_hour: argmax(&a.hours) as u32,
                weekend_pct: if a.commits > 0 { pct(a.weekend, a.commits) } else { 0.0 },
                after_hours_pct: if a.commits > 0 { pct(a.after_hours, a.commits) } else { 0.0 },
                first: a.days.first().copied(),
                last: a.days.last().copied(),
            }
        })
        .collect();
    out.sort_by(|a, b| b.commits.cmp(&a.commits).then(b.previous_commits.cmp(&a.previous_commits)).then_with(|| a.name.cmp(&b.name)));
    // A name that two merged identities share is printed once; keep names unique for reading.
    let mut seen = HashSet::new();
    for p in &mut out {
        if !seen.insert(p.name.to_lowercase()) {
            p.name = format!("{} (2)", p.name);
        }
    }
    out
}
