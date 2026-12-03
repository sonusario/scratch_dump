# bat_ps_to_sql — rewrite

A from-scratch rewrite of the single-file `.bat`/PowerShell → SQL Server bridge
in the parent folder. Same core idea, hardened boundary, cleaner internals.

## What it is

Double-click `app.bat`. The batch header relaunches the file under PowerShell,
which starts a tiny HTTP listener on a random **loopback** port and opens your
default browser to it. The page calls back into PowerShell, which runs
**whitelisted stored procedures** against SQL Server using **Windows
(integrated) authentication** and returns JSON. No install, no runtime, no
service — one file you can send over chat.

```
Browser (localhost:<port>)  ──fetch──►  PowerShell HttpListener  ──SqlClient──►  SQL Server
        ▲  HTML shell + token                 ▲  proc whitelist          Integrated Security
        └──────────── app.bat (single file) ──┘
```

## Run it

1. Edit the config at the top of `app.bat`, or copy `app.config.example.json`
   to `app.config.json` next to `app.bat` and set `SqlServer`, `Database`, and
   the `AllowedProcs` list.
2. Run `setup.sql` against your database (creates `dbo.AppViews` and the two
   sample procs, seeds the `Home` view).
3. Double-click `app.bat`.

Set `"ShowConsole": true` to watch the request log live; `app.log` is written
next to the script when `LogToFile` is true.

## What changed, and why

| Area | Original | Rewrite |
|------|----------|---------|
| **Browser code from DB** | `usp_GetAppView` returned a `ClientScript` column that the page ran with `new Function(view.ClientScript)()`. Any write to `dbo.AppViews` = arbitrary JS in the operator's browser. | **Removed.** Views store markup only. Behaviour is bound through `data-action` / `data-view-init` attributes mapped to a fixed client-side registry. The DB can change layout, never run code. |
| **Local bridge auth** | None. Any local process — or any website in your browser via a form post / DNS-rebinding — could `POST /api/exec` and run your whitelisted procs. | A 256-bit **session token** is minted per launch, injected into the shell, and required on every `/api/*` call via `X-App-Token`. A foreign origin can't read the shell, so it can't learn the token. Plus a strict `Host`-header check. Toggle with `RequireToken` (default on). |
| **Content Security Policy** | None. | `default-src 'none'` with a per-load script **nonce**; DB-supplied markup is inert even if it contains `<script>`. |
| **SQL parameters** | `AddWithValue` only (infers types; can wreck plan reuse and mis-type strings/dates). | Still accepts simple name→value, but a parameter may carry an explicit `SqlDbType` (`{ "value": 5, "type": "Int" }`) for stable typing. |
| **Resource disposal** | Connection closed; command/adapter left to GC. | Adapter, command, and connection all `Dispose()`d in `finally`. |
| **Config** | Hard-coded constants in the script. | External `app.config.json` (falls back to in-script defaults), so the same file ships to several environments unmodified. |
| **Logging** | `Write-Host` only when console shown. | Structured, timestamped levels to console and/or rolling `app.log`. |
| **Connection string** | `TrustServerCertificate=True` only. | Adds `Encrypt=True` and an `Application Name` so the session is identifiable in `sys.dm_exec_sessions`. |
| **Script context** | Relied on ambient state; `$PSScriptRoot` is lost in the polyglot. | Recovers its own folder from an env var the batch header exports, so config/log paths are reliable. |
| **HTML rendering** | Values interpolated straight into table cells. | Cell and header values HTML-escaped before render. |

## Security model (read before deploying)

- **The port is on `localhost`, which is not a trust boundary by itself.**
  Other processes and other browser origins can reach it. The session token is
  what actually gates the API; keep it that way.
- **The token is not about the network — it is about the operator's own
  browser.** The listener is loopback-only, so an internal network and Windows
  auth already handle remote callers. The real local threat is a malicious or
  compromised web page the operator has open in the *same* browser issuing a
  cross-origin `POST` to `localhost:<port>` (CSRF / DNS-rebinding). Such a
  request authenticates as the logged-in user, so **Windows integrated auth
  cannot stop it** — the token can, because a foreign page can't read the shell
  to learn it. If you accept that risk (e.g. a locked-down kiosk account), set
  `"RequireToken": false`; otherwise leave it on. It is invisible to the user
  either way.
- **Least privilege at the database.** The whitelist in the app and the
  `GRANT EXECUTE` statements in `setup.sql` are two independent gates — the app
  login should have execute rights on the whitelisted procs and nothing else
  (no direct table access). Keep both lists in sync.
- **Stored procedures are the contract.** Never add a proc that runs dynamic
  SQL from its parameters; parameterize inside the proc. The bridge only ever
  calls procs by name with typed parameters — it never issues ad-hoc SQL.
- **Windows auth means the operator's own identity** reaches SQL Server. Audit
  there, not in the bridge.

## Files

| File | Purpose |
|------|---------|
| `app.bat` | The whole program: launcher, HTTP listener, SQL executor, HTML shell. |
| `setup.sql` | Creates `dbo.AppViews`, the sample procs, and seeds the Home view. |
| `app.config.example.json` | Copy to `app.config.json` and edit. |

## Known limitations

- Single-user, single-session by design. Each launch = one browser tab + one
  listener that exits a few seconds after the tab closes.
- Windows + PowerShell 5.1 (`System.Data.SqlClient`) assumed. On PowerShell 7+
  with the newer `Microsoft.Data.SqlClient`, adjust the assembly/type names.
- Not meant to face a network. Loopback only; do not add a non-loopback prefix.
