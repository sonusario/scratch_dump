#!/usr/bin/env bash
# Makes the default branch mergeable by you only. Agents can open PRs, never merge.
# Usage:  bash scripts/protect-main.sh OWNER/REPO
# Works on any public repo, and on private repos if you have GitHub Pro.
# Safe to re-run: it replaces its own ruleset by name.
set -euo pipefail
repo=${1:?usage: protect-main.sh OWNER/REPO}
name="owner-merges-only"

info=$(gh api "repos/$repo" --jq '.visibility + " " + .owner.login')
vis=${info% *}; owner=${info#* }
plan=$(gh api user --jq '.plan.name // "unknown"')
if [ "$vis" = "private" ] && [ "$plan" = "free" ]; then
  echo "Note: $repo is private and your GitHub plan is Free." >&2
  echo "      Rulesets on private repos need GitHub Pro, so this would not be enforced." >&2
  echo "      See README section 3, step 5." >&2
  exit 1
fi

body=$(cat <<'JSON'
{
  "name": "owner-merges-only",
  "target": "branch",
  "enforcement": "active",
  "conditions": { "ref_name": { "include": ["~DEFAULT_BRANCH"], "exclude": [] } },
  "bypass_actors": [
    { "actor_id": 5, "actor_type": "RepositoryRole", "bypass_mode": "always" }
  ],
  "rules": [
    { "type": "deletion" },
    { "type": "non_fast_forward" },
    { "type": "update", "parameters": { "update_allows_fetch_and_merge": false } },
    { "type": "pull_request", "parameters": {
        "required_approving_review_count": 1,
        "require_code_owner_review": true,
        "require_last_push_approval": true,
        "dismiss_stale_reviews_on_push": true,
        "required_review_thread_resolution": false
    } }
  ]
}
JSON
)

existing=$(gh api "repos/$repo/rulesets" --jq ".[] | select(.name==\"$name\") | .id" || true)
if [ -n "$existing" ]; then
  printf '%s' "$body" | gh api -X PUT "repos/$repo/rulesets/$existing" --input - >/dev/null
  echo "Updated ruleset $existing on $repo"
else
  printf '%s' "$body" | gh api -X POST "repos/$repo/rulesets" --input - >/dev/null
  echo "Created ruleset on $repo"
fi

# No auto-merge: nothing merges without you clicking Merge after the last push.
gh api -X PATCH "repos/$repo" -F allow_auto_merge=false >/dev/null
# Actions' own token may not approve PRs.
gh api -X PUT "repos/$repo/actions/permissions/workflow" \
  -f default_workflow_permissions=read -F can_approve_pull_request_reviews=false

# CODEOWNERS: make you the owner of everything, so only your approval counts.
echo
echo "Make sure .github/CODEOWNERS in $repo contains:   * @$owner"
echo "Check: gh api repos/$repo/rules/branches/\$(gh api repos/$repo --jq .default_branch)"
