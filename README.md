# GitHub Organization Statistics

A Rust CLI tool to query GitHub organizations and retrieve comprehensive statistics including repository counts, contributors, commits, and code changes over a specified time period.

## Features

- Count active public and private repositories (excludes archived)
- Track total commits within a date range
- Calculate total code additions and deletions
- Identify unique contributors across all repositories
- Support for time-based filtering with ISO 8601 date formats
- Pagination support for organizations with many repositories
- Progress tracking for processing multiple repositories

## Required GitHub Token Permissions

This tool requires a **fine-grained personal access token** with the following permissions:

### Repository Access
- **All repositories** (recommended) or select specific organization repositories

### Repository Permissions
- **Contents**: Read access (required to fetch commits and commit details)
- **Metadata**: Read access (automatically included, required for repository information)

### Creating a Fine-Grained Token

1. Go to GitHub Settings → Developer settings → Personal access tokens → Fine-grained tokens
2. Click "Generate new token"
3. Set token name and expiration
4. Under "Repository access", select:
   - "All repositories" (for all org repos), or
   - "Only select repositories" (choose specific repos)
5. Under "Permissions → Repository permissions", set:
   - **Contents**: Read-only
   - **Metadata**: Read-only (automatically set)
6. If querying organization repositories, ensure your token has access to the organization
7. Generate and save the token securely

## Installation

Make sure you have Rust installed. Then build the project:

```bash
cargo build --release
```

The binary will be available at `target/release/github-org-stats`.

## Usage

### Basic Usage

```bash
github-org-stats --org <ORG_NAME> --token <GITHUB_TOKEN>
```

### Using Environment Variable for Token

```bash
export GITHUB_TOKEN="your_github_token_here"
github-org-stats --org <ORG_NAME>
```

### With Date Range

```bash
github-org-stats \
  --org <ORG_NAME> \
  --token <GITHUB_TOKEN> \
  --since 2024-01-01T00:00:00Z \
  --until 2024-12-31T23:59:59Z
```

### With Specific Repositories Only

```bash
github-org-stats \
  --org <ORG_NAME> \
  --token <GITHUB_TOKEN> \
  --include repo1,repo2,repo3
```

### Command-Line Options

- `--org, -o <ORG_NAME>`: GitHub organization name (required)
- `--token, -t <TOKEN>`: GitHub personal access token (required, can use `GITHUB_TOKEN` env var)
- `--since, -s <DATE>`: Start date for statistics (ISO 8601 format, e.g., `2024-01-01T00:00:00Z`)
- `--until, -u <DATE>`: End date for statistics (ISO 8601 format, e.g., `2024-12-31T23:59:59Z`)
- `--include, -i <REPOS>`: Only include these repositories (comma-separated list, e.g., `repo1,repo2,repo3`)

## Example Output

```
=== GitHub Organization Statistics ===

Organization: example-org
Period start: 2024-01-01 00:00:00 UTC
Period end: 2024-12-31 23:59:59 UTC

Fetching repositories...
Found 15 active repositories (10 public, 5 private)

Analyzing commits...
  [1/15] Processing repo-1...
  [2/15] Processing repo-2...
  ...

=== Results ===

Active Repositories:
  Public:  10
  Private: 5
  Total:   15

Commit Statistics:
  Total commits:    1,234
  Total additions:  +45,678
  Total deletions:  -12,345
  Net change:       33,333

Contributors:
  Unique contributors: 23

=== Required GitHub Token Permissions ===

For a fine-grained personal access token, you need:
  • Repository access: All repositories (or specific org repositories)
  • Repository permissions:
    - Contents: Read access
    - Metadata: Read access (automatically included)

For organization repositories, ensure the token has access to the organization.
```

## How It Works

1. Fetches all repositories for the specified organization
2. Filters out archived repositories
3. Counts public vs private repositories
4. For each active repository:
   - Fetches all commits within the specified date range (or all commits if no range specified)
   - Retrieves detailed commit information including additions/deletions
   - Collects unique contributor information
5. Aggregates statistics across all repositories
6. Displays comprehensive results

## Rate Limiting

The GitHub API has rate limits. For authenticated requests with a personal access token:
- 5,000 requests per hour

For organizations with many repositories and commits, the tool may take some time to complete and could approach rate limits. The tool handles pagination automatically and will report errors if rate limits are exceeded.

## Error Handling

The tool includes robust error handling:
- API errors are reported with status codes and messages
- Empty repositories (409 errors) are handled gracefully
- Individual commit fetch failures are logged as warnings but don't stop the entire process
- Connection issues and authentication errors are reported clearly

## Dependencies

- `tokio`: Async runtime
- `reqwest`: HTTP client for GitHub API
- `serde` & `serde_json`: JSON serialization
- `chrono`: Date/time handling
- `clap`: CLI argument parsing
- `anyhow`: Error handling

## License

This project is open source and available under the MIT License.
