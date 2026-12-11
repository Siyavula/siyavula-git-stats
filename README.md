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
  `monassis-templates` (CMS template publishes, not code), `siyavula.research`, `screenshot_diff` (screenshot
  uploads) and `siyavula.models` (deprecated, moved into `siyavula.portal`) are left out; name them in
  `--include` to count them.
- **Commits:** merges are left out. So are bots (dependabot, semantic-release, GitHub Actions) and CI commits
  (`[skip ci]`, image bumps, "Merge <sha> into <sha> [repo]" syncs), plus commits tagged `[repo <sha>]` that copy
  a commit from another repo. Release commits are counted separately, as **prod releases** (the deploy repo's own
  release commits, one per run of its release action) and **app releases** (release commits in every other repo,
  one per merge to main). The pins each app release writes into deploy's `k8s/prod` are not counted again.
- **Dates:** author dates, so rebases don't move work between years. Weekday, hour and after-hours numbers use
  the author's own time zone.
- **Lines:** lock files, minified files, source maps, snapshots and vendored folders (`vendor/`, `node_modules/`,
  `dist/`, `dbt_packages/`) are left out of added/removed lines, as are images and fonts. So are bulk commits
  (adding over 20,000 lines or changing over 1,000 files: imports, generated icon sets); those still count as
  commits. A revert of a bulk commit is bulk too, so the pair cancels out. Everything left out is reported.
- **Shallow clones:** a shallow clone's cut-off commit would show the whole repo as added, so it is skipped. If the
  clone has no history before the period, the report warns: run `git fetch --unshallow` there.
- **People:** one person can commit under several names and emails. Their commits are joined if they share an
  email or a name, and `.mailmap` is honoured. Only counts of people are reported, never per-person numbers.
  "New contributors" means people with no commits in any analysed repo before the period started.

## License

MIT
