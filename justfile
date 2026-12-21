# Every command humans, agents, and CI use. Run `just` to list them.

set shell := ["bash", "-euo", "pipefail", "-c"]
export COREPACK_ENABLE_DOWNLOAD_PROMPT := "0"

web := "pnpm --dir web"

default:
    @just --list --unsorted

# One-time setup after cloning (or in a new worktree).
setup:
    {{web}} install --frozen-lockfile
    {{web}} exec lefthook install
    {{web}} exec playwright install chromium
    cargo fetch --locked

# Run the Rust server (API on 127.0.0.1:8640).
run:
    cargo run --locked -p saffron-server

# Run the web dev server (proxies /api to the Rust server).
dev-web:
    {{web}} dev

# Format everything.
fmt:
    cargo fmt --all
    {{web}} format

# Check formatting without writing.
fmt-check:
    cargo fmt --all --check
    {{web}} format:check

# Lint Rust (clippy, warnings are errors) and web (oxlint).
lint:
    cargo clippy --workspace --all-targets --locked -- -D warnings
    {{web}} lint

# Type-check the web app.
typecheck:
    {{web}} typecheck

# Run all tests.
test:
    cargo nextest run --workspace --locked --no-tests=warn
    {{web}} test

# End-to-end tests: the built app in Chromium, with the axe accessibility checks.
test-e2e:
    {{web}} exec playwright test

# Opt-in tests that call live market data providers over the internet.
live:
    cargo nextest run --workspace --locked --run-ignored only -E 'binary(live)'

# Dependency policy: licenses, advisories, sources.
deny:
    cargo deny check

# Production build: the web bundle, then the binary that embeds it.
build:
    {{web}} build
    cargo build --release --locked

# Delete the Rust build folder once it passes `limit` GiB. Cargo never removes old
# build files, so it grows until the disk is full; the next build starts cold.
trim-target limit="40":
    #!/usr/bin/env bash
    set -euo pipefail
    if [ ! -d target ]; then exit 0; fi
    # A build running beside this may remove files mid-count; du then exits 1, and
    # prints nothing when the whole folder went.
    size=$({ du -s --block-size=1G target 2>/dev/null || true; } | cut -f1)
    if [ "${size:-0}" -gt "{{limit}}" ]; then
      echo "target/ holds ${size} GiB, over {{limit}}: cleaning"
      cargo clean
    fi

# The full gate. CI runs exactly this; run it before every push.
gate: trim-target fmt-check typecheck lint test test-e2e deny build

# Wait for the GitHub Actions run of a commit and follow it to the end; exits
# non-zero when the run fails. Without `workflow` it follows the newest run of
# the commit; name one (CI, Release) when the commit starts several.
ci-watch ref="HEAD" workflow="":
    #!/usr/bin/env bash
    set -euo pipefail
    sha=$(git rev-parse "{{ref}}^{commit}")
    filter=(--commit "$sha" --limit 1 --json databaseId --jq '.[0].databaseId // empty')
    if [ -n "{{workflow}}" ]; then filter+=(--workflow "{{workflow}}"); fi
    id=""
    for _ in $(seq 40); do
      id=$(gh run list "${filter[@]}" || true)
      if [ -n "$id" ]; then break; fi
      sleep 15
    done
    if [ -z "$id" ]; then echo "no run for $sha after 10 minutes" >&2; exit 1; fi
    gh run watch "$id" --exit-status --interval 60
