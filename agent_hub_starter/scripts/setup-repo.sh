#!/usr/bin/env bash
# One-time setup for the agent hub repo. Run from inside the cloned repo
# after `gh auth login`. Safe to re-run.
set -euo pipefail

repo=$(gh repo view --json nameWithOwner,visibility --jq '.nameWithOwner + " " + .visibility')
name=${repo% *}; vis=${repo#* }
if [ "$vis" != "PRIVATE" ]; then
  echo "Refusing: $name is $vis. The agent hub must be private." >&2
  exit 1
fi
echo "Configuring $name (private)"

# Labels
gh label create "mode:ask"     --color 0E8A16 --description "Call-response: answer only, no file changes" --force
gh label create "mode:task"    --color 1D76DB --description "Agentic: change files, open a draft PR"      --force
gh label create "needs-human"  --color B60205 --description "An agent stopped and is waiting for you"      --force
gh label create "handoff"      --color FBCA04 --description "An agent asked for another agent's help"     --force

# Variables. AGENTS_ENABLED starts OFF; flip it on when you're ready (README step 6.6).
gh variable set AGENTS_ENABLED        --body "false"
gh variable set CLAUDE_DAILY_CAP      --body "15"
gh variable set MAX_BOT_COMMENTS      --body "12"
gh variable set CLAUDE_ASK_MAX_TURNS  --body "6"
gh variable set CLAUDE_TASK_MAX_TURNS --body "25"
gh variable set TRUSTED_BOTS          --body "[]"

# Read-only default token, and Actions may not approve PRs.
gh api -X PUT "repos/$name/actions/permissions/workflow" \
  -f default_workflow_permissions=read \
  -F can_approve_pull_request_reviews=false

echo
echo "Done. Next: add the secret interactively (it is never echoed or saved to history):"
echo "  gh secret set CLAUDE_CODE_OAUTH_TOKEN"
