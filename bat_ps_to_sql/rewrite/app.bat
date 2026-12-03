<# :: ===========================================================================
:: app.bat  --  single-file .bat / PowerShell polyglot launcher
:: ---------------------------------------------------------------------------
:: Double-click this file. The .bat header (this block) relaunches it under
:: PowerShell; PowerShell ignores the ":" label line and runs the script body
:: below. The whole program lives in one file you can hand someone over chat.
:: ===========================================================================
@echo off
setlocal
set "SELF=%~f0"
:: -STA so WinForms/clipboard calls behave; -NoProfile for a clean, fast start.
powershell -NoProfile -ExecutionPolicy Bypass -STA -Command ^
  "$ErrorActionPreference='Stop'; Invoke-Expression ([System.IO.File]::ReadAllText([Environment]::GetEnvironmentVariable('SELF')))"
exit /b %errorlevel%
#>

# ============================================================================
#  bat_ps_to_sql  --  rewrite
#  A zero-install local bridge: a clickable file opens a browser UI that talks
#  to SQL Server through whitelisted stored procedures over Windows auth.
#
#  This rewrite keeps the original's single-file convenience and adds a real
#  security boundary, typed SQL parameters, external config, structured
#  logging, and a clean shutdown. See README.md for the full rationale.
# ============================================================================

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# The polyglot loses $PSScriptRoot (we were Invoke-Expression'd), so recover
# our own folder from the env var the .bat header exported.
$ScriptPath = [Environment]::GetEnvironmentVariable('SELF')
$ScriptDir  = if ($ScriptPath) { Split-Path -Parent $ScriptPath } else { (Get-Location).Path }

# ----------------------------------------------------------------------------
# 1. CONFIG  --  external app.config.json next to this file, with safe defaults
# ----------------------------------------------------------------------------
$Defaults = [ordered]@{
    SqlServer      = 'YOUR_SERVER_NAME'
    Database       = 'YOUR_DB_NAME'
    # Only these procs may ever be called. Empty list = deny everything.
    AllowedProcs   = @('dbo.usp_GetAppView', 'dbo.usp_GetUserData')
    ConnectTimeout = 10
    CommandTimeout = 30
    ShowConsole    = $false
    LogToFile      = $true
    # Require the per-launch token on /api calls. This defends against the
    # operator's OWN browser being driven by a malicious page (CSRF / DNS
    # rebinding against localhost) -- a threat Windows auth cannot stop, since
    # such a request runs under the logged-in user's identity. Set to $false
    # only if you accept that local-browser risk.
    RequireToken   = $true
}

$ConfigFile = Join-Path $ScriptDir 'app.config.json'
$Config = $Defaults
if (Test-Path $ConfigFile) {
    try {
        $fromFile = Get-Content -Raw -LiteralPath $ConfigFile | ConvertFrom-Json
        foreach ($k in @($Defaults.Keys)) {
            if ($fromFile.PSObject.Properties.Name -contains $k) { $Config[$k] = $fromFile.$k }
        }
    } catch {
        Write-Warning "Could not parse app.config.json, using defaults: $($_.Exception.Message)"
    }
}

Add-Type -AssemblyName System.Data

# ----------------------------------------------------------------------------
# 2. LOGGING  --  structured, timestamped, optional console + rolling file
# ----------------------------------------------------------------------------
$LogFile = Join-Path $ScriptDir 'app.log'
function Write-Log {
    param([string]$Level, [string]$Message)
    $line = "{0} [{1}] {2}" -f (Get-Date -Format 'yyyy-MM-dd HH:mm:ss.fff'), $Level, $Message
    if ($Config.ShowConsole) { Write-Host $line }
    if ($Config.LogToFile) {
        try { Add-Content -LiteralPath $LogFile -Value $line -Encoding UTF8 } catch { }
    }
}

if ($Config.ShowConsole) {
    Add-Type -Name Win32 -Namespace Native -MemberDefinition '[DllImport("kernel32.dll")] public static extern IntPtr GetConsoleWindow(); [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr hWnd, int nCmdShow);'
    [Native.Win32]::ShowWindow([Native.Win32]::GetConsoleWindow(), 5) | Out-Null
}

Write-Log INFO "Starting. Server=$($Config.SqlServer) Database=$($Config.Database) AllowedProcs=$($Config.AllowedProcs.Count)"

# ----------------------------------------------------------------------------
# 3. SESSION TOKEN  --  defeats CSRF / DNS-rebinding against the local port
#    A random secret is minted per launch, injected into the HTML shell, and
#    required on every /api/* call via the X-App-Token header. A web page in
#    another origin cannot read our HTML, so it cannot learn the token, so it
#    cannot drive the bridge even though the port is on localhost.
# ----------------------------------------------------------------------------
$TokenBytes = New-Object byte[] 32
[System.Security.Cryptography.RandomNumberGenerator]::Create().GetBytes($TokenBytes)
$SessionToken = [Convert]::ToBase64String($TokenBytes).TrimEnd('=').Replace('+','-').Replace('/','_')

# ----------------------------------------------------------------------------
# 4. DYNAMIC PORT  --  grab a free loopback port
# ----------------------------------------------------------------------------
function Get-FreePort {
    $tcp = New-Object System.Net.Sockets.TcpListener([System.Net.IPAddress]::Loopback, 0)
    $tcp.Start()
    $port = $tcp.LocalEndpoint.Port
    $tcp.Stop()
    return $port
}
$Port   = Get-FreePort
$Prefix = "http://localhost:$Port/"

# ----------------------------------------------------------------------------
# 5. STORED-PROCEDURE EXECUTOR  --  Windows auth, whitelist, typed parameters
#    Params may be a simple name->value map (types inferred) OR carry an
#    explicit SqlDbType via { value = ...; type = 'Int' } to keep plan reuse
#    stable and avoid AddWithValue's silent mis-typing of strings/dates.
# ----------------------------------------------------------------------------
function Invoke-StoredProcedure {
    param([string]$ProcName, [hashtable]$Params = @{})

    if (-not $Config.AllowedProcs -or $Config.AllowedProcs -notcontains $ProcName) {
        throw "Security block: '$ProcName' is not in the allowed-procedures list."
    }

    $connStr = "Server=$($Config.SqlServer);Database=$($Config.Database);Integrated Security=True;TrustServerCertificate=True;Encrypt=True;Connect Timeout=$($Config.ConnectTimeout);Application Name=bat_ps_to_sql;"
    $conn = New-Object System.Data.SqlClient.SqlConnection($connStr)
    $cmd  = $conn.CreateCommand()
    $cmd.CommandType    = [System.Data.CommandType]::StoredProcedure
    $cmd.CommandText    = $ProcName
    $cmd.CommandTimeout = $Config.CommandTimeout

    foreach ($key in $Params.Keys) {
        $name = if ($key.StartsWith('@')) { $key } else { "@$key" }
        $spec = $Params[$key]
        if ($spec -is [hashtable] -and $spec.ContainsKey('type')) {
            $p = $cmd.Parameters.Add($name, [System.Data.SqlDbType]$spec.type)
            $p.Value = if ($null -eq $spec.value) { [DBNull]::Value } else { $spec.value }
        } else {
            $val = if ($null -eq $spec) { [DBNull]::Value } else { $spec }
            [void]$cmd.Parameters.AddWithValue($name, $val)
        }
    }

    $adapter = New-Object System.Data.SqlClient.SqlDataAdapter($cmd)
    $dataset = New-Object System.Data.DataSet
    try {
        [void]$adapter.Fill($dataset)
    } finally {
        $adapter.Dispose(); $cmd.Dispose(); $conn.Dispose()
    }

    # Wrap every table as a true array so 0/1-row sets never collapse to scalars.
    $resultSets = New-Object System.Collections.ArrayList
    foreach ($table in $dataset.Tables) {
        $rows = New-Object System.Collections.ArrayList
        foreach ($r in $table.Rows) {
            $obj = [ordered]@{}
            foreach ($col in $table.Columns) {
                $obj[$col.ColumnName] = if ($r[$col] -is [DBNull]) { $null } else { $r[$col] }
            }
            [void]$rows.Add($obj)
        }
        [void]$resultSets.Add($rows.ToArray())
    }
    return ,$resultSets.ToArray()
}

# ----------------------------------------------------------------------------
# 6. HTML SHELL  --  static UI. The DB returns DATA only; it never ships
#    executable JavaScript. Interactivity is wired to a fixed client-side
#    action registry via data-action attributes, so write access to the DB
#    can change layout/text but can no longer run code in the browser.
# ----------------------------------------------------------------------------
$Csp = "default-src 'none'; style-src 'unsafe-inline'; script-src 'nonce-__NONCE__'; connect-src 'self'; img-src 'self' data:; worker-src blob:;"
$Nonce = [Guid]::NewGuid().ToString('N')

$HtmlShell = @'
<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta http-equiv="Content-Security-Policy" content="__CSP__">
  <title>Internal SQL App</title>
  <style>
    body { font-family: system-ui, -apple-system, sans-serif; margin: 2rem; background: #f4f6f8; color: #1f2937; }
    .card { background: #fff; padding: 1.5rem; border-radius: 8px; box-shadow: 0 1px 3px rgba(0,0,0,.1); max-width: 960px; margin: auto; }
    button { background: #2563eb; color: #fff; border: 0; padding: .5rem 1rem; border-radius: 4px; cursor: pointer; margin-right: .5rem; }
    button:hover { background: #1d4ed8; }
    input { padding: .45rem; border: 1px solid #cbd5e1; border-radius: 4px; margin-right: .5rem; }
    table { border-collapse: collapse; width: 100%; }
    th, td { border: 1px solid #e2e8f0; padding: .4rem .6rem; text-align: left; }
    th { background: #f1f5f9; }
    dialog { border: 0; border-radius: 8px; padding: 0; max-width: 480px; width: 90%; box-shadow: 0 10px 25px rgba(0,0,0,.2); }
    dialog::backdrop { background: rgba(15,23,42,.5); }
    .modal-header { background: #dc2626; color: #fff; padding: 1rem 1.25rem; font-weight: 600; }
    .modal-body { padding: 1.25rem; line-height: 1.5; }
    .modal-tech { background: #f1f5f9; padding: .75rem; border-radius: 4px; font-family: monospace; font-size: .85rem; margin-top: .75rem; word-break: break-word; color: #334155; }
    .modal-footer { padding: .75rem 1.25rem; background: #f8fafc; text-align: right; border-top: 1px solid #e2e8f0; }
  </style>
</head>
<body>
  <div class="card">
    <h2>Internal SQL Server App</h2>
    <div><button data-action="loadHome">Load Home View</button></div>
    <hr style="margin:1rem 0;border:0;border-top:1px solid #e5e7eb;">
    <div id="dynamic-container"><p>Connecting to SQL Server...</p></div>
  </div>

  <dialog id="msgBox">
    <div class="modal-header" id="msgTitle">Connection Error</div>
    <div class="modal-body">
      <div id="msgText">An unexpected error occurred.</div>
      <div id="msgDetails" class="modal-tech"></div>
    </div>
    <div class="modal-footer"><button data-action="dismiss">Dismiss</button></div>
  </dialog>

  <script nonce="__NONCE__">
    const TOKEN = "__TOKEN__";

    function showError(title, msg, tech = '') {
      console.error(`[${title}] ${msg}`, tech);
      msgTitle.textContent = title;
      msgText.textContent  = msg;
      const d = document.getElementById('msgDetails');
      if (tech) { d.textContent = tech; d.style.display = 'block'; } else { d.style.display = 'none'; }
      const box = document.getElementById('msgBox');
      if (!box.open) box.showModal();
    }

    async function callProc(proc, params = {}) {
      let res;
      try {
        res = await fetch('/api/exec', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json', 'X-App-Token': TOKEN },
          body: JSON.stringify({ proc, params })
        });
      } catch (e) {
        showError('Local Bridge Unreachable', 'Could not reach the local background service. Please relaunch app.bat.', e.message);
        throw e;
      }
      let json;
      try { json = await res.json(); }
      catch (e) { showError('Invalid Server Response', 'Unreadable response from the local service.', `HTTP ${res.status}: ${e.message}`); throw e; }
      if (!res.ok || !json.ok) {
        const m = json.error || `HTTP ${res.status}`;
        showError('Database Error', 'The request could not be completed on SQL Server. Check VPN/network and permissions.', `Procedure: ${proc}\n${m}`);
        throw new Error(m);
      }
      return json.data;
    }

    // DB-driven layout, rendered as TEXT/markup only -- never executed.
    async function loadView(viewName) {
      const sets = await callProc('dbo.usp_GetAppView', { ViewName: viewName });
      const view = sets[0]?.[0];
      if (!view) { showError('Missing View', `Screen "${viewName}" was not found.`, 'Run setup.sql and check dbo.AppViews.'); return; }
      const c = document.getElementById('dynamic-container');
      c.innerHTML = view.HtmlBody || '';         // CSP blocks inline/remote script in here
      c.querySelectorAll('[data-view-init]').forEach(el => {
        const fn = VIEW_ACTIONS[el.getAttribute('data-view-init')];
        if (fn) fn(el);
      });
    }

    function renderTable(container, rows) {
      if (!rows || !rows.length) { container.textContent = 'No rows.'; return; }
      const cols = Object.keys(rows[0]);
      const esc = s => String(s ?? '').replace(/[&<>]/g, c => ({ '&':'&amp;','<':'&lt;','>':'&gt;' }[c]));
      container.innerHTML =
        '<table><tr>' + cols.map(c => `<th>${esc(c)}</th>`).join('') + '</tr>' +
        rows.map(r => '<tr>' + cols.map(c => `<td>${esc(r[c])}</td>`).join('') + '</tr>').join('') +
        '</table>';
    }

    function exportCsv(filename, rows) {
      if (!rows || !rows.length) { showError('Export Empty', 'No data to export.'); return; }
      const headers = Object.keys(rows[0]);
      const esc = v => { const s = String(v ?? '').replace(/"/g, '""'); return /[",\n\r]/.test(s) ? `"${s}"` : s; };
      const csv = [headers.join(','), ...rows.map(r => headers.map(h => esc(r[h])).join(','))].join('\r\n');
      const a = document.createElement('a');
      a.href = URL.createObjectURL(new Blob([csv], { type: 'text/csv;charset=utf-8;' }));
      a.download = filename; a.click(); URL.revokeObjectURL(a.href);
    }

    // Named handlers the DB-supplied markup is allowed to trigger.
    const VIEW_ACTIONS = {
      userDataGrid(root) {
        const btn = root.querySelector('[data-run]');
        const out = root.querySelector('[data-grid]');
        if (!btn) return;
        btn.addEventListener('click', async () => {
          const dept = (root.querySelector('[data-dept]')?.value) || null;
          const sets = await callProc('dbo.usp_GetUserData', { FilterDept: dept });
          const rows = sets[0] || [];
          renderTable(out, rows);
          const csv = root.querySelector('[data-csv]');
          if (csv) csv.onclick = () => exportCsv('user_data.csv', rows);
        });
      }
    };

    const CLICK_ACTIONS = {
      loadHome: () => loadView('Home'),
      dismiss:  () => document.getElementById('msgBox').close()
    };
    document.addEventListener('click', e => {
      const a = e.target.closest('[data-action]');
      if (a && CLICK_ACTIONS[a.dataset.action]) { e.preventDefault(); CLICK_ACTIONS[a.dataset.action](); }
    });

    // Heartbeat: an unthrottled worker pings so the bridge exits when the tab closes.
    const worker = new Worker(URL.createObjectURL(new Blob(
      ['setInterval(() => postMessage(0), 3000);'], { type: 'application/javascript' })));
    let missed = 0;
    worker.onmessage = async () => {
      try {
        const r = await fetch('/api/ping', { headers: { 'X-App-Token': TOKEN } });
        if (!r.ok) throw new Error('HTTP ' + r.status);
        missed = 0;
      } catch (e) {
        if (++missed === 3) showError('Local Application Disconnected', 'The background helper stopped. Close this tab and relaunch app.bat.', e.message);
      }
    };
    window.addEventListener('beforeunload', () => navigator.sendBeacon('/api/exit?token=' + encodeURIComponent(TOKEN)));
    window.addEventListener('DOMContentLoaded', () => loadView('Home'));
  </script>
</body>
</html>
'@

$HtmlShell = $HtmlShell.Replace('__CSP__', $Csp.Replace('__NONCE__', $Nonce)).Replace('__NONCE__', $Nonce).Replace('__TOKEN__', $SessionToken)

# ----------------------------------------------------------------------------
# 7. HTTP LISTENER  --  loopback only, token-guarded API, heartbeat watchdog
# ----------------------------------------------------------------------------
$listener = New-Object System.Net.HttpListener
$listener.Prefixes.Add($Prefix)
$listener.Start()
Write-Log INFO "Listening on $Prefix"
Start-Process $Prefix

$lastPing     = [DateTime]::UtcNow
$timeoutSec   = 10
$contextTask  = $listener.GetContextAsync()

function Test-Token($request) {
    $hdr = $request.Headers['X-App-Token']
    if (-not $hdr) { $hdr = $request.QueryString['token'] }   # for sendBeacon on exit
    return ($hdr -eq $SessionToken)
}

try {
    while ($listener.IsListening) {
        if ($contextTask.Wait(1000)) {
            $context     = $contextTask.Result
            $contextTask = $listener.GetContextAsync()
            $request  = $context.Request
            $response = $context.Response
            $path     = $request.Url.AbsolutePath

            # Reject anything that isn't aimed at our own loopback host.
            $host = $request.Headers['Host']
            if ($host -ne "localhost:$Port" -and $host -ne "127.0.0.1:$Port") {
                $response.StatusCode = 400
                $response.Close(); continue
            }

            if ($path -ne '/api/ping') { Write-Log DEBUG "$($request.HttpMethod) $path" }

            $contentType = 'application/json; charset=utf-8'
            $bytes       = $null
            $shouldExit  = $false

            # Everything under /api (except the static shell) needs the token,
            # unless RequireToken is disabled in config.
            if ($Config.RequireToken -and $path.StartsWith('/api') -and -not (Test-Token $request)) {
                $response.StatusCode = 403
                $bytes = [Text.Encoding]::UTF8.GetBytes('{"ok":false,"error":"Forbidden: missing or bad token"}')
                $response.ContentType = $contentType
                $response.ContentLength64 = $bytes.Length
                $response.OutputStream.Write($bytes, 0, $bytes.Length)
                $response.Close(); continue
            }

            switch ($path) {
                '/' {
                    $contentType = 'text/html; charset=utf-8'
                    $bytes = [Text.Encoding]::UTF8.GetBytes($HtmlShell)
                }
                '/favicon.ico' { $response.StatusCode = 204; $bytes = [byte[]]@() }
                '/api/ping'    { $lastPing = [DateTime]::UtcNow; $bytes = [Text.Encoding]::UTF8.GetBytes('{"ok":true}') }
                '/api/exit'    { $shouldExit = $true; $bytes = [Text.Encoding]::UTF8.GetBytes('{"ok":true}') }
                '/api/exec' {
                    $lastPing = [DateTime]::UtcNow
                    try {
                        $reader = New-Object System.IO.StreamReader($request.InputStream, $request.ContentEncoding)
                        $body   = $reader.ReadToEnd() | ConvertFrom-Json
                        $paramHash = @{}
                        if ($null -ne $body.params) {
                            foreach ($prop in $body.params.PSObject.Properties) { $paramHash[$prop.Name] = $prop.Value }
                        }
                        $data    = Invoke-StoredProcedure -ProcName $body.proc -Params $paramHash
                        $json    = @{ ok = $true; data = $data } | ConvertTo-Json -Depth 10 -Compress
                        $bytes   = [Text.Encoding]::UTF8.GetBytes($json)
                    } catch {
                        Write-Log ERROR "/api/exec: $($_.Exception.Message)"
                        $response.StatusCode = 500
                        $json  = @{ ok = $false; error = $_.Exception.Message } | ConvertTo-Json -Compress
                        $bytes = [Text.Encoding]::UTF8.GetBytes($json)
                    }
                }
                default {
                    $response.StatusCode = 404
                    $bytes = [Text.Encoding]::UTF8.GetBytes('{"ok":false,"error":"Not Found"}')
                }
            }

            $response.ContentType     = $contentType
            $response.ContentLength64 = $bytes.Length
            if ($bytes.Length -gt 0) { $response.OutputStream.Write($bytes, 0, $bytes.Length) }
            $response.Close()
            if ($shouldExit) { Write-Log INFO 'Exit requested by client.'; break }
        }

        if (([DateTime]::UtcNow - $lastPing).TotalSeconds -gt $timeoutSec) {
            Write-Log INFO 'Heartbeat timeout; shutting down.'; break
        }
    }
} finally {
    $listener.Stop(); $listener.Close()
    Write-Log INFO 'Stopped.'
}
