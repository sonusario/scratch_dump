# Agent Hub: AI services talking to you and to each other through GitHub

A setup guide for Claude Pro, ChatGPT Plus, GitHub Copilot Pro, and the free Google tools.
It uses GitHub as the message bus and puts hard caps on usage and on what agents can do.
Current as of December 2026. These products change quickly, so check each settings page as you go.

---

## 0. The design in one screen

**One private repository is the hub.** You talk to agents in issues and pull requests, and
they reply there. GitHub notifications on your phone and desktop are your inbox.

| Service | How it joins GitHub | What you pay with | Secrets stored in GitHub |
|---|---|---|---|
| **GitHub Copilot Pro** | Built in. Assign an issue to Copilot or `@copilot` on a PR. Can also run **Claude** and **Codex** as agents | Copilot AI credits (1,500/mo on Pro) + Actions minutes | **None** |
| **ChatGPT Plus → Codex** | ChatGPT's GitHub connector. `@codex` on issues/PRs, plus automatic code review | Your Plus Codex allowance (5-hour and weekly windows) | **None** |
| **Claude Pro → Claude Code Action** | A workflow in the repo (`/claude-ask`, `/claude-task`) | Your Pro limits (5-hour session and weekly), shared with claude.ai chat | **One**: `CLAUDE_CODE_OAUTH_TOKEN` |
| **Gemini Code Assist on GitHub** (free) | GitHub app. Reviews PRs automatically, answers `/gemini` | Free, capped at 33 PRs/day | **None** |
| **Jules** (free) | GitHub app. You start tasks at jules.google.com, it opens PRs | Free, 15 tasks/day, 3 at a time | **None** |
| **Meta Muse** (free) | **Left out.** See §9.4 | n/a | n/a |

**Why this shape:**

- **Four of the five services hold no secret in your repo.** Each one connects through its
  own GitHub app, installed on that one repo. You can revoke any of them in one click,
  and there's nothing in the repo to steal.
- **Every paid service is capped by the subscription itself**, as long as you turn off the
  overage options (§2). The worst a runaway loop can do is use up this week's allowance.
  It can't put money on your card.
- **An agent can only be started by you**, by default. Agents ask each other for help by
  posting a *handoff request*, and you forward it with one tap (§7). You can later let
  named bots call Claude directly, with a hop limit (§8).

**Ground rules this guide follows:**

1. **Cost:** any service is allowed, API keys included, as long as charges can't build up.
   That means a hard cap that blocks usage rather than billing for it.
2. **Merging:** agents may open PRs on public repos when you've asked them to.
   They must never be able to merge to `main`.
3. **Free isn't automatically safe.** Each option that the looser cost rule lets in was
   checked for security and data use before it was added (§12).

---

## 1. Lock down your accounts (15 min, do this first)

1. **GitHub:** Settings → Password and authentication. Turn on a passkey or security key,
   then review your recovery codes.
2. **GitHub:** Settings → Applications. Look at the **Installed GitHub Apps** and
   **Authorized OAuth Apps** tabs and revoke anything you don't recognise.
3. **GitHub:** Settings → Developer settings → Personal access tokens. **Delete any you don't need.**
   This setup needs **no** personal access tokens.
4. **Claude, ChatGPT and Google:** turn on 2FA for each account.
5. **Training toggles** (do this if you'll put private code in the hub):
   - ChatGPT: Settings → Data controls → *Improve the model for everyone* → off.
   - Claude: Settings → Privacy → the model-improvement toggle → off.
   - GitHub: Settings → Copilot → turn off any option that lets GitHub use your data for product improvement.
   - Gemini Code Assist (consumer) runs under Google's consumer terms. Read them before you
     point it at code you consider sensitive.

---

## 2. Stop runaway spending at the billing layer (10 min)

These settings are what actually make runaway usage cost $0. Everything in the repo is a second layer on top.

| Where | Setting | Why |
|---|---|---|
| **claude.ai** → Settings → Usage | **Usage credits: Disabled**. Leave auto-reload off and don't buy credits | With credits off, hitting your Pro limit simply stops Claude until the 5-hour or weekly window resets. In early 2026 one user reported the toggle turning itself back on, so check it monthly. |
| **ChatGPT** → Codex Settings → Usage | Don't buy credits. **Auto top-up off** | Plus users can buy credits after hitting the limit, and auto top-up can do it for you. With both off, Codex stops at the limit. |
| **GitHub** → Settings → Billing → Budgets and alerts | **Copilot additional usage: $0 / stop usage** | Individual plans stop at the included credits by default. Confirm that a $0 budget with "stop usage when budget limit is reached" is in place. |
| **GitHub** → same page | **Actions budget: $0** | With a card on file, Actions spending defaults to $0 until you set a budget. Keep it that way. Private repos on GitHub Free get $12 of Actions time a month (≈2,000 Linux minutes). |
| **GitHub** → same page | **Email alerts at 75% / 90% / 100%** of included usage | So you hear about heavy use before you hit the wall. |

> Copilot's cloud agent and Copilot code review spend both AI credits **and** Actions minutes.
> The $0 Actions budget caps the minutes.

---

## 3. Create the hub repo (10 min)

1. Create a **private** repo, e.g. `agent-hub`. *Initialize with a README* so the default branch exists.
2. Copy this starter kit into it (README, `AGENTS.md`, `CLAUDE.md`, `.github/`, `.gemini/`, `scripts/`),
   then commit and push.
3. In `.github/CODEOWNERS`, replace `YOUR-GITHUB-USERNAME` with your login.
4. Run `bash scripts/setup-repo.sh` (needs the `gh` CLI, logged in). It:
   - refuses to run if the repo isn't private
   - creates the labels `mode:ask`, `mode:task`, `needs-human`, `handoff`
   - creates the repo variables, with **`AGENTS_ENABLED=false`** (the kill switch starts off)
   - sets the workflow token to **read-only by default** and stops Actions from approving PRs
5. **Make `main` mergeable by you only.** Run `bash scripts/protect-main.sh OWNER/agent-hub`.
   It creates a ruleset named `owner-merges-only` on the default branch, which does the following:
   - **Restrict updates:** only bypass actors can update `main`, and that includes merging.
     The only bypass actor is the *Repository admin* role, which is you. GitHub Apps
     (Claude, Codex, Copilot, Jules) don't hold that role, so they can't merge, even with write access.
   - **Require a PR with Code Owner approval after the last push.** With `* @you` in CODEOWNERS,
     only your approval counts, and an agent pushing after you approve resets it.
   - Blocks force pushes and deletion of `main`.
   - Turns off **auto-merge** and stops Actions from approving PRs.

   > ⚠️ **Plan check.** Rulesets and CODEOWNERS are enforced on **private** repos only
   > with **GitHub Pro** ($4/mo flat, not metered). On GitHub Free they work on public repos only,
   > and the script refuses rather than pretend. Copilot Pro is a different subscription from GitHub Pro.
   > If you stay on GitHub Free, the private hub can't enforce "you merge". Copilot still can't merge
   > by design, but the Claude and Codex apps could technically push to `main` there.
   > Your options:
   > (a) buy GitHub Pro;
   > (b) treat the private hub as a scratch space and only move code into protected public repos; or
   > (c) leave `/claude-task` and `@codex` tasks out of the private hub and use only the ask modes there.
6. **Actions allowlist.** Settings → Actions → General → *Allow …, and select non-…, actions*:
   allow only `actions/*` and `anthropics/claude-code-action@*`. Tick *Require actions to be pinned to a full-length commit SHA*
   if it's offered.
7. **Fork PRs.** On the same page, set *Approval for running fork pull request workflows*
   to require approval for **all outside collaborators**.
8. **Secret scanning and push protection.** Settings → Code security. Turn on whatever is available
   for your account. Also turn on *push protection for yourself* (Settings → Code security, at the account level).

---

## 4. Call-response agents first: Gemini and Codex review (10 min)

Start with these because they **answer and review but never push code**, so the risk is low.

### 4.1 Gemini Code Assist on GitHub (free)
1. Install the **Gemini Code Assist** app from the GitHub Marketplace. When it asks which
   repositories, choose **Only select repositories → `agent-hub`**.
2. The committed `.gemini/config.yaml` sets it to review only, at medium severity and above.
3. Use it: open any PR and it posts a summary and a review. Comment **`/gemini review`**,
   **`/gemini summary`**, or `/gemini <question>`.
4. Free cap: 33 PRs a day. It won't comment on files under `.github/workflows`.

### 4.2 Codex (ChatGPT Plus)
1. Go to chatgpt.com/codex → connect GitHub. When the GitHub app install asks about access, choose
   **Only select repositories → `agent-hub`**.
2. Create an **environment** for `agent-hub`. Leave **internet access off**. This is the default, and
   it stops a prompt-injected task from sending your code anywhere.
3. Codex Settings → Code review → turn on for `agent-hub` if you want an automatic second reviewer.
   It only flags serious (P0/P1) issues.
4. Use it: comment **`@codex <question>`** for an answer, or **`@codex <task>`** to start a cloud
   task that produces a PR.
5. If `@codex` doesn't respond, disconnect and reconnect GitHub in ChatGPT → Settings → Connectors.
   That fix is often reported on the OpenAI forum.

---

## 5. Agentic workers: Copilot (plus Claude and Codex inside it) and Jules (15 min)

### 5.1 Copilot cloud agent
1. github.com → your avatar → Copilot settings → **Cloud/Coding agent** → enable it for
   **`agent-hub` only**.
2. Partner agents: in the same settings, toggle **Claude** and/or **Codex** on.
   These run inside GitHub and **spend Copilot credits, not your Claude or ChatGPT limits**.
   That's a useful way to use those models when your own subscriptions are near their caps.
3. Keep these defaults, because they are the safety features:
   - Copilot can push **only** to its own `copilot/…` branch, and it can't merge.
   - Workflows on its PRs **don't run until you click "Approve and run workflows"**.
   - Its firewall is on. Don't add domains to the allowlist unless a task needs them.
4. Use it: open a **Task** issue (the template asks for acceptance criteria and scope),
   then **Assignees → Copilot** (or pick Claude or Codex as the agent). On its PR, comment
   `@copilot <change>` to iterate.

### 5.2 Jules (free)
1. jules.google.com → sign in → connect GitHub → **Only select repositories → `agent-hub`**.
2. Start a task there. Jules shows a **plan you approve before it edits anything**, then opens a PR.
3. Free tier: 15 tasks a day, 3 running at once. It's a good choice for routine work you queue up.

---

## 6. Claude Code Action (the one secret) (15 min)

Claude is the only service that needs a credential stored in GitHub, so it gets the most guarding.

### 6.1 Install the Claude GitHub app
Install it from github.com/apps/claude. Choose **Only select repositories → `agent-hub`**.

### 6.2 Make the subscription token
On your own machine with Claude Code installed:
```bash
claude setup-token
```
Approve it in the browser. It prints a token (`sk-ant-oat01-…`) that is **valid for one year**
and tied to your Pro subscription. The command doesn't save the token anywhere.

### 6.3 Store it without leaving a trace
```bash
gh secret set CLAUDE_CODE_OAUTH_TOKEN      # paste when prompted; not echoed, not in history
```
Then clear your terminal scrollback. Rules for this token:
- Store it as a **repository** secret on the private hub only. Never an org-wide secret,
  never in a public repo, never in a file.
- Put a calendar reminder 11 months out to rotate it.
- **To revoke it:** claude.ai → Settings → Claude Code → authorization tokens.
  There's no CLI revoke command, so learn where this page is before you need it.

### 6.4 Pin the actions to commit SHAs
Floating tags like `@v1` can be moved to different code. Replace each `@v1`/`@v4` in
`.github/workflows/claude.yml` with the full SHA:
```bash
gh api repos/anthropics/claude-code-action/commits/v1 --jq .sha
gh api repos/actions/checkout/commits/v4 --jq .sha
```
Write it as `uses: anthropics/claude-code-action@<sha>  # v1.x.y`. Use **v1.0.94 or later**:
earlier versions had a bypass that let a forged bot skip the permission check.

### 6.5 What the workflow enforces
`.github/workflows/claude.yml` runs only when **all** of these are true:

1. **Kill switch:** the repo variable `AGENTS_ENABLED` is `true`.
2. **Explicit command:** the comment contains `/claude-ask` or `/claude-task`.
3. **Who:** the commenter is the repo **OWNER**. Bots can trigger it only if you list their
   exact logins in `TRUSTED_BOTS`, which starts empty.
4. **Daily cap:** fewer than `CLAUDE_DAILY_CAP` (15) Claude runs in the last 24 hours.
5. **Hop limit:** fewer than `MAX_BOT_COMMENTS` (12) bot comments in the thread.
   When it's hit, the thread gets the `needs-human` label and stops.

Each run also has a **turn cap** (6 for ask, 25 for task), a **job timeout** (10 and 30 minutes),
**one run per thread at a time**, and **web fetch disabled**. In `/claude-ask` mode the job token
is **read-only**, so Claude can't push even if a prompt injection tells it to.

### 6.6 Arm it and test
```bash
gh variable set AGENTS_ENABLED --body true
```
Open an **Ask** issue and comment `/claude-ask what does AGENTS.md tell you to do?`.
Then open a small **Task** issue and comment `/claude-task`. Expect a branch and a PR link,
with nothing pushed to `main`. If the read-only ask job fails on authentication, remove its
`github_token:` line. That falls back to the Claude app's token, and the `--disallowedTools`
list still blocks edits.

---

## 7. How agents call on each other (safe by default)

**What happens out of the box:**

- **Comments that the workflow posts with `GITHUB_TOKEN` never start another workflow.**
  GitHub blocks this to prevent recursion.
- Claude's action **ignores bots** unless you name them.
- Copilot's PRs **can't start CI** without your click.
- So by default nothing loops, and agents can't summon each other.

**The handoff protocol in `AGENTS.md`:** when an agent hits something another agent can do
better, it ends with a `### Handoff request` block naming the target, the reason, and an exact
ask. GitHub notifies you. To forward it, reply with the target's trigger. On your phone that's one comment:

| To | You comment |
|---|---|
| Claude | `/claude-ask …` or `/claude-task …` |
| Codex | `@codex …` |
| Copilot | assign the issue to Copilot, or `@copilot …` on its PR |
| Gemini | `/gemini …` (on a PR) |
| Jules | paste the ask into jules.google.com |

**Who has which tools** (so the handoffs make sense):

- **Codex:** strong P0/P1 bug review, and runs in a cloud sandbox with internet off.
- **Copilot:** native to GitHub, with issue context and MCP tools. It can also host Claude and Codex on Copilot credits.
- **Claude:** runs inside your Actions runner with this repo's checkout, so it's good at whole-repo reasoning and edits.
- **Gemini:** free, always-on reviewer. Use it as a second opinion that costs nothing.
- **Jules:** free, plan-first, async. Good for work you queue up.

---

## 8. Optional: let named bots call Claude directly

Do this only after a couple of weeks of the manual protocol working well.

1. Find the bot's **exact login** from a comment it has posted. Codex usually posts as
   `chatgpt-codex-connector[bot]`. Hover the avatar to confirm.
2. Set the two variables:
   ```bash
   gh variable set TRUSTED_BOTS --body '["chatgpt-codex-connector[bot]"]'
   gh variable set CLAUDE_ALLOWED_BOTS --body 'chatgpt-codex-connector'   # format per the action's docs/security.md
   ```
3. List bots by exact name. **Never use `*`.** A wildcard lets any GitHub App that can comment
   start Claude, and that is how a published bypass on this action worked.
4. Leave `MAX_BOT_COMMENTS` low. Every bot reply counts toward it, so even a ping-pong between
   two agents stops on its own and labels the thread `needs-human`.

---

## 9. Public repos: agents open PRs, only you merge

Agents may work on your public repos when you task them, and they deliver a PR.
Nothing an agent can do lands on `main` without you.

### 9.1 Per public repo (5 min each)
1. Run `bash scripts/protect-main.sh OWNER/REPO` (rulesets are free on public repos), then add
   `* @YOUR-LOGIN` to that repo's `.github/CODEOWNERS`.
2. When you install each agent app, add this repo to its **Only select repositories** list.
   Don't switch any app to "All repositories".
3. Settings → Actions → General: require approval for fork PR workflows from **all outside contributors**.

### 9.2 Which agents and how
| Agent | On a public repo | Why |
|---|---|---|
| **Copilot cloud agent** (and Claude or Codex via Copilot) | ✅ Assign the issue to it | Only people with write access can assign it. It pushes only to `copilot/…` and can't merge. No secret in the repo. **This is how to use Claude on public repos.** |
| **Codex** `@codex <task>` | ✅ | No secret in the repo. Cloud tasks run with internet off. |
| **Jules** | ✅ Started by you at jules.google.com | No secret in the repo. You approve its plan first. |
| **Gemini Code Assist** | ✅ Review only | Free. Strangers' PRs can use up the 33/day cap, but it can't cost money. To review only on request, set `pull_request_opened.code_review: false`. |
| **Codex automatic review** | ⚠️ Set to **your PRs only** ("Follow personal preferences"), or ask manually with `@codex review` | If set to review every PR, **strangers' PRs would spend your Plus allowance**. |
| **Claude workflow** (`claude.yml`) | ❌ Not on public repos | It holds your subscription token. On a public repo, anyone can write text Claude will read. A successful prompt injection could get Claude to post the token in a public comment. The workflow now refuses to run if the repo isn't private. |

### 9.3 Still true
- Agents can't change visibility, because none of them has the admin role.
- The `AGENTS.md` rules now also say: never merge, approve, auto-merge or push to the
  default branch, and only open a PR on a public repo when your request in that thread asks for one.
  The ruleset is what enforces this. `AGENTS.md` just keeps agents from trying.

### 9.4 Meta Muse is still excluded, for a sharper reason now
Muse has no built-in GitHub connector, so linking it means giving Muse a personal access token.
**Any comment made with that token is posted as you, with OWNER status.** Whoever holds the token
could type `/claude-task` or `@codex …` and run your agents on your subscriptions. That's the exact
"someone else uses my services" risk you ranked highest. Keep Muse for work outside GitHub.
The same rule applies to any tool that asks for a GitHub token with issue or PR write access.

---

## 10. Choosing "ask" (call-response) or "task" (agentic)

Use **ask** unless every one of these is true:

1. The result is **a diff**, not an answer.
2. You can write **acceptance criteria** (a test passes, a behaviour appears).
3. You can name the **files in scope**.
4. You're ready to **review a PR** soon.

| Situation | Mode | Cheapest good pick |
|---|---|---|
| "Explain this", "is this safe?", "summarise this PR" | Ask | Gemini `/gemini` (free) → Claude `/claude-ask` |
| Review before merging | Ask | Gemini (automatic) + Codex review (automatic) |
| Small fix with clear tests | Task | Jules (free) or Copilot |
| Multi-file change needing deep repo reasoning | Task | Claude `/claude-task`, or Claude via Copilot if your Pro limits are tight |
| You're unsure what you want | Ask first, then turn the answer into a Task issue | – |

Asks are short and cheap. Tasks can use a large share of a 5-hour window, so keep them small and well-scoped.

---

## 11. Weekly hygiene (5 min) and the panic button

**Weekly:**
- claude.ai → Settings → Usage: check that usage credits are still **disabled**.
- ChatGPT → Codex usage. GitHub → Billing → Copilot credits and Actions minutes.
- Repo → Actions tab: look for runs you didn't expect.
- Settings → Applications → installed apps: each should still be limited to **select repositories**.

**Panic button**, in order of speed:
1. `gh variable set AGENTS_ENABLED --body false`. This stops the Claude workflow at once.
2. Settings → Actions → General → **Disable actions**. This stops every workflow, Copilot's included.
3. Uninstall the app that's misbehaving (Settings → Applications), or revoke the Claude token at claude.ai.

**Later (optional):** GitHub Agentic Workflows (`gh-aw`) adds sandboxed runners, a network
firewall, and "safe outputs" that let agents request writes without holding write permission.
Its Copilot engine can run on your Copilot subscription. It's still in early development, so
revisit it once it's stable.

---

## 12. Options the looser cost rule let in, and how each was judged

| Option | Can it charge you? | Security and data check | Verdict |
|---|---|---|---|
| **Gemini CLI GitHub Action** with a free AI Studio key | No, as long as the Google Cloud project has **no billing account** linked. Free quota then just runs out. | ❌ Two maximum-severity (CVSS 10) flaws in 2026. One from April let prompt injection in a GitHub issue run commands in CI. Another, disclosed **Dec 1 2026**, affects its triage workflows. The action also installs the newest CLI unless you pin it. **And** on the free tier Google may use your prompts and code to improve its products, with human reviewers. | **Deferred.** Gemini Code Assist already gives free Gemini review with no key. Look again in a few months. Even then: public repos only, pinned versions, no shell tool. |
| **GitHub Models** (free inference with the built-in token) | No | – | **Not available.** GitHub retired it on July 30, 2026. |
| **Meta Muse** with a GitHub token | Free tier is capped | ❌ The token would let anyone who holds it run your agents (§9.4). | **Excluded.** |
| **GitHub Agentic Workflows** (`gh-aw`) with the Copilot engine | No. Uses Copilot credits, which are capped | ✅ Strong design: sandboxed runner, network firewall, and agents can only request writes through checked "safe outputs". ⚠️ Still in early development and may change. | **Later.** It's the best candidate for a future upgrade to the agent-to-agent handoff (§7). |
| Bring-your-own-API-key tools in general (OpenRouter free models, etc.) | Varies | Each one means another key stored in GitHub, plus unknown data handling | **Not added.** Nothing here does something your current set can't. |

---

## Sources

- Claude Code GitHub Actions docs: code.claude.com/docs/en/github-actions
- claude-code-action security notes: github.com/anthropics/claude-code-action (docs/security.md)
- Claude usage credits: support.claude.com/en/articles/12429409
- Codex cloud, GitHub, code review, pricing: developers.openai.com/codex
- ChatGPT credits: help.openai.com/en/articles/12642688
- Copilot usage-based billing (individuals): docs.github.com/en/copilot/concepts/billing/usage-based-billing-for-individuals
- Claude and Codex agents for Copilot Pro: github.blog/changelog/2026-02-26-claude-and-codex-now-available-for-copilot-business-pro-users
- Copilot cloud agent risks and mitigations: docs.github.com/en/copilot/concepts/agents/cloud-agent/risks-and-mitigations
- GITHUB_TOKEN and workflow triggering: docs.github.com/en/actions/how-tos/write-workflows/choose-when-workflows-run/trigger-a-workflow
- GitHub Actions billing: docs.github.com/en/billing/concepts/product-billing/github-actions
- Gemini Code Assist on GitHub: developers.google.com/gemini-code-assist/docs/review-github-code
- run-gemini-cli (API-key only): github.com/google-github-actions/run-gemini-cli
- Jules plans: jules.google.com
- Wiz, AI-powered GitHub Actions security: wiz.io/blog/github-actions-security-ai-powered-actions-vulnerabilities
- GitHub Agentic Workflows: github.github.com/gh-aw
- Rulesets, plan availability and available rules: docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/managing-rulesets
- Codex automatic review settings: developers.openai.com/codex/integrations/github
- Gemini CLI CVSS 10 advisory: osv.dev/vulnerability/GHSA-wpqr-6v78-jr5g ; Dec 2026 triage advisory GHSA-g6vw-c6rx-j9ph
- Gemini API terms (unpaid services and data use): ai.google.dev/gemini-api/terms
- GitHub Models retirement: github.blog/changelog/2026-07-30-github-models-is-now-retired
