# Git Wrapped

A Rust CLI that gives year-in-review numbers for every Siyavula repo cloned under a folder, compared with the year before.

## Usage

```bash
cargo run --release -- --path ~/Work/deploy                 # this year so far, vs the same stretch of last year
cargo run --release -- --path ~/Work/deploy --year 2025     # a whole past year, vs the year before
cargo run --release -- --path ~/Work/deploy --fetch         # update origin/* in each clone first
cargo run --release -- --path ~/Work/deploy --json wrapped.json
cargo run --release -- --path ~/Work/deploy --list-repos    # just show which repos would be read
```

Other options: `--since/--until` for a custom period, `--include`/`--exclude` with GitHub repo names,
`--generated` for more path fragments to leave out of line counts, `--org` for another GitHub owner.

## What gets counted

- **Repos:** every git clone under `--path`, nested ones included, whose origin is in the `Siyavula` GitHub org.
  A repo cloned in several places is counted once. Each is read from its default branch (`main` or `master`),
  using whichever local or `origin/` copy is newest. Without `--fetch`, that's only as current as your last fetch.
  `monassis-templates` (CMS template publishes, not code) and `siyavula.research` are left out; name them in
  `--include` to count them.
- **Commits:** merges are left out. So are bots (dependabot, semantic-release, GitHub Actions) and CI commits
  (`[skip ci]`, image bumps, "Merge <sha> into <sha> [repo]" syncs), plus commits tagged `[repo <sha>]` that copy
  a commit from another repo. Release commits are counted separately as releases.
- **Dates:** author dates, so rebases don't move work between years. Weekday, hour and after-hours numbers use
  the author's own time zone.
- **Lines:** lock files, minified files, source maps, snapshots and vendored folders (`vendor/`, `node_modules/`,
  `dist/`, `dbt_packages/`) are left out of added/removed lines. The amount left out is reported.
- **People:** one person can commit under several names and emails. Their commits are joined if they share an
  email or a name, and `.mailmap` is honoured. Only counts of people are reported, never per-person numbers.
  "New contributors" means people with no commits in any analysed repo before the period started.

## License

MIT
