<# :
@echo off
start "" /min powershell -NoProfile -ExecutionPolicy Bypass -WindowStyle Normal -Command "Invoke-Expression ([System.IO.File]::ReadAllText('%~f0'))"
exit /b
#>

# Change -WindowStyle Hidden to Normal if you want to see raw PowerShell startup errors



# ==============================================================================
# 1. CONFIGURATION
# ==============================================================================
$SqlServer = "YOUR_SERVER_NAME"
$Database  = "YOUR_DB_NAME"
$AllowedProcs = @("dbo.usp_GetAppView", "dbo.usp_GetUserData")

# Set to $true during development to pop open a live PowerShell console log
$ShowConsole  = $false

Add-Type -AssemblyName System.Data

if ($ShowConsole) {
    Add-Type -Name Win32 -Namespace Native -MemberDefinition '[DllImport("kernel32.dll")] public static extern IntPtr GetConsoleWindow(); [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr hWnd, int nCmdShow);'
    [Native.Win32]::ShowWindow([Native.Win32]::GetConsoleWindow(), 5) | Out-Null
}

function Write-DebugLog($msg) {
    if ($ShowConsole) { Write-Host "[$(Get-Date -Format 'HH:mm:ss')] $msg" }
}

# ==============================================================================
# 2. DYNAMIC PORT FINDER
# ==============================================================================
function Get-FreePort {
    $tcp = New-Object System.Net.Sockets.TcpListener([System.Net.IPAddress]::Loopback, 0)
    $tcp.Start()
    $port = $tcp.LocalEndpoint.Port
    $tcp.Stop()
    return $port
}

$Port   = Get-FreePort
$Prefix = "http://localhost:$Port/"

# ==============================================================================
# 3. STORED PROCEDURE EXECUTOR (WINDOWS AUTH)
# ==============================================================================
function Invoke-StoredProcedure {
    param(
        [string]$ProcName,
        [hashtable]$Params = @{}
    )

    if ($AllowedProcs.Count -gt 0 -and $AllowedProcs -notcontains $ProcName) {
        throw "Security Block: Stored procedure '$ProcName' is not in the allowed list."
    }

    $connStr = "Server=$SqlServer;Database=$Database;Integrated Security=True;TrustServerCertificate=True;Connect Timeout=10;"
    $conn = New-Object System.Data.SqlClient.SqlConnection($connStr)
    $cmd  = $conn.CreateCommand()
    $cmd.CommandType = [System.Data.CommandType]::StoredProcedure
    $cmd.CommandText = $ProcName

    foreach ($key in $Params.Keys) {
        $paramName = if ($key.StartsWith("@")) { $key } else { "@$key" }
        $val = if ($null -eq $Params[$key]) { [DBNull]::Value } else { $Params[$key] }
        [void]$cmd.Parameters.AddWithValue($paramName, $val)
    }

    $adapter = New-Object System.Data.SqlClient.SqlDataAdapter($cmd)
    $dataset = New-Object System.Data.DataSet

    try {
        $conn.Open()
        [void]$adapter.Fill($dataset)
    } finally {
        $conn.Close()
    }

    # Ensure each table is always wrapped as a true array, even when 0 or 1 rows exist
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

# ==============================================================================
# 4. INITIAL HTML / CSS / JS SHELL
# ==============================================================================
$HtmlShell = @'
<!DOCTYPE html>
<html lang="en">
<head>
    <meta charset="utf-8">
    <title>Internal SQL App</title>
    <style>
        body { font-family: system-ui, -apple-system, sans-serif; margin: 2rem; background: #f4f6f8; color: #1f2937; }
        .card { background: #fff; padding: 1.5rem; border-radius: 8px; box-shadow: 0 1px 3px rgba(0,0,0,0.1); max-width: 960px; margin: auto; }
        button { background: #2563eb; color: #fff; border: none; padding: 0.5rem 1rem; border-radius: 4px; cursor: pointer; margin-right: 0.5rem; }
        button:hover { background: #1d4ed8; }
        input { padding: 0.45rem; border: 1px solid #cbd5e1; border-radius: 4px; margin-right: 0.5rem; }
        th { background: #f1f5f9; text-align: left; }
        
        /* Custom Message Box Styling */
        dialog { border: none; border-radius: 8px; padding: 0; max-width: 480px; width: 90%; box-shadow: 0 10px 25px rgba(0,0,0,0.2); }
        dialog::backdrop { background: rgba(15, 23, 42, 0.5); }
        .modal-header { background: #dc2626; color: white; padding: 1rem 1.25rem; font-weight: 600; display: flex; justify-content: space-between; align-items: center; }
        .modal-body { padding: 1.25rem; line-height: 1.5; }
        .modal-tech { background: #f1f5f9; padding: 0.75rem; border-radius: 4px; font-family: monospace; font-size: 0.85rem; margin-top: 0.75rem; word-break: break-word; color: #334155; }
        .modal-footer { padding: 0.75rem 1.25rem; background: #f8fafc; text-align: right; border-top: 1px solid #e2e8f0; }
    </style>
</head>
<body>
    <div class="card">
        <h2>Internal SQL Server App</h2>
        <div>
            <button onclick="loadView('Home')">Load Home View</button>
        </div>
        <hr style="margin: 1rem 0; border: 0; border-top: 1px solid #e5e7eb;">
        <div id="dynamic-container">
            <p>Connecting to SQL Server...</p>
        </div>
    </div>

    <!-- User-Friendly Error Message Box (Replaces alert()) -->
    <dialog id="msgBox">
        <div class="modal-header">
            <span id="msgTitle">Connection Error</span>
        </div>
        <div class="modal-body">
            <div id="msgText">An unexpected error occurred.</div>
            <div id="msgDetails" class="modal-tech"></div>
        </div>
        <div class="modal-footer">
            <button onclick="document.getElementById('msgBox').close()">Dismiss</button>
        </div>
    </dialog>

    <script>
        // Unified Error Handler: Logs to Console AND displays user-friendly modal
        function showError(title, userMessage, technicalDetails = '') {
            console.error(`[${title}] ${userMessage}`, technicalDetails);
            document.getElementById('msgTitle').textContent = title;
            document.getElementById('msgText').textContent = userMessage;
            
            const detailBox = document.getElementById('msgDetails');
            if (technicalDetails) {
                detailBox.textContent = technicalDetails;
                detailBox.style.display = 'block';
            } else {
                detailBox.style.display = 'none';
            }
            
            const dialog = document.getElementById('msgBox');
            if (!dialog.open) dialog.showModal();
        }

        // 1. Unthrottled Web Worker Heartbeat with local bridge disconnect detection
        let missedPings = 0;
        const workerCode = `setInterval(() => postMessage('tick'), 3000);`;
        const workerBlob = new Blob([workerCode], { type: 'application/javascript' });
        const heartbeatWorker = new Worker(URL.createObjectURL(workerBlob));
        
        heartbeatWorker.onmessage = async () => {
            try {
                const res = await fetch('/api/ping');
                if (!res.ok) throw new Error(`HTTP ${res.status}`);
                missedPings = 0;
            } catch (err) {
                missedPings++;
                console.warn(`Heartbeat failed (${missedPings}/3):`, err);
                if (missedPings === 3) {
                    showError(
                        'Local Application Disconnected',
                        'The background helper process stopped responding. Please close this tab and relaunch App.bat.',
                        err.message
                    );
                }
            }
        };

        // 2. Instant shutdown signal when user closes the tab/window
        window.addEventListener('beforeunload', () => {
            navigator.sendBeacon('/api/exit');
        });

        // 3. Call whitelisted SQL Stored Procedures with full error handling
        async function callProc(procName, params = {}) {
            let res;
            try {
                res = await fetch('/api/exec', {
                    method: 'POST',
                    headers: { 'Content-Type': 'application/json' },
                    body: JSON.stringify({ proc: procName, params })
                });
            } catch (networkErr) {
                showError(
                    'Local Bridge Unreachable',
                    'Could not communicate with the local background service. Please restart the application.',
                    networkErr.message
                );
                throw networkErr;
            }

            let json;
            try {
                json = await res.json();
            } catch (parseErr) {
                showError(
                    'Invalid Server Response',
                    'Received an unreadable response from the local service.',
                    `HTTP ${res.status}: ${parseErr.message}`
                );
                throw parseErr;
            }

            if (!res.ok || !json.ok) {
                const errMsg = json.error || `HTTP Error ${res.status}`;
                showError(
                    'Database Error',
                    'Unable to complete the request on SQL Server. Check your network/VPN connection or permissions.',
                    `Procedure: ${procName}\nDetails: ${errMsg}`
                );
                throw new Error(errMsg);
            }

            return json.data;
        }

        // 4. Load dynamic HTML + JS view from SQL Server
        async function loadView(viewName) {
            try {
                const sets = await callProc('dbo.usp_GetAppView', { ViewName: viewName });
                const view = sets[0]?.[0];
                if (!view) {
                    showError(
                        'Missing Application View',
                        `The requested screen ("${viewName}") was not found in the database.`,
                        'Verify that Setup.sql was executed and dbo.AppViews contains this ViewName.'
                    );
                    return;
                }

                const container = document.getElementById('dynamic-container');
                container.innerHTML = view.HtmlBody || '';

                if (view.ClientScript) {
                    const scriptFn = new Function(view.ClientScript);
                    scriptFn();
                }
            } catch (err) {
                // Already handled and displayed by callProc(), logged here for stack trace
                console.error('loadView aborted:', err);
            }
        }

        // 5. Client-side CSV Export Helper
        function exportCsv(filename, rows) {
            if (!rows || !rows.length) {
                showError('Export Empty', 'There is no data available to export.');
                return;
            }
            const headers = Object.keys(rows[0]);
            const escapeVal = (v) => {
                if (v === null || v === undefined) return '';
                const str = String(v).replace(/"/g, '""');
                return /[",\n\r]/.test(str) ? `"${str}"` : str;
            };
            const csvContent = [
                headers.join(','),
                ...rows.map(r => headers.map(h => escapeVal(r[h])).join(','))
            ].join('\r\n');

            const blob = new Blob([csvContent], { type: 'text/csv;charset=utf-8;' });
            const link = document.createElement('a');
            link.href = URL.createObjectURL(blob);
            link.download = filename;
            link.click();
            URL.revokeObjectURL(link.href);
        }

        window.addEventListener('DOMContentLoaded', () => loadView('Home'));
    </script>
</body>
</html>
'@

# ==============================================================================
# 5. ASYNC HTTP LISTENER WITH HEARTBEAT WATCHDOG
# ==============================================================================
$listener = New-Object System.Net.HttpListener
$listener.Prefixes.Add($Prefix)
$listener.Start()
Write-DebugLog "Listening on $Prefix"

Start-Process $Prefix

$lastPing = [DateTime]::UtcNow
$timeoutSeconds = 10
$contextTask = $listener.GetContextAsync()

try {
    while ($listener.IsListening) {
        if ($contextTask.Wait(1000)) {
            $context     = $contextTask.Result
            $contextTask = $listener.GetContextAsync()

            $request  = $context.Request
            $response = $context.Response
            $path     = $request.Url.AbsolutePath

            if ($path -ne "/api/ping") { Write-DebugLog "$($request.HttpMethod) $path" }

            $contentType = "application/json; charset=utf-8"
            $outputBytes = $null
            $shouldExit  = $false

            switch ($path) {
                "/" {
                    $contentType = "text/html; charset=utf-8"
                    $outputBytes = [System.Text.Encoding]::UTF8.GetBytes($HtmlShell)
                }
                "/favicon.ico" {
                    $response.StatusCode = 204
                    $outputBytes = [byte[]]@()
                }
                "/api/ping" {
                    $lastPing    = [DateTime]::UtcNow
                    $outputBytes = [System.Text.Encoding]::UTF8.GetBytes('{"status":"ok"}')
                }
                "/api/exit" {
                    $shouldExit  = $true
                    $outputBytes = [System.Text.Encoding]::UTF8.GetBytes('{"status":"closing"}')
                }
                "/api/exec" {
                    $lastPing = [DateTime]::UtcNow
                    try {
                        $reader = New-Object System.IO.StreamReader($request.InputStream, $request.ContentEncoding)
                        $body   = $reader.ReadToEnd() | ConvertFrom-Json

                        $paramHash = @{}
                        if ($null -ne $body.params) {
                            foreach ($prop in $body.params.PSObject.Properties) {
                                $paramHash[$prop.Name] = $prop.Value
                            }
                        }

                        $data = Invoke-StoredProcedure -ProcName $body.proc -Params $paramHash
                        $payload = @{ ok = $true; data = $data }
                        $json = ConvertTo-Json -InputObject $payload -Depth 10 -Compress
                        $outputBytes = [System.Text.Encoding]::UTF8.GetBytes($json)
                    } catch {
                        Write-DebugLog "ERROR in /api/exec: $($_.Exception.Message)"
                        $response.StatusCode = 500
                        $json = @{ ok = $false; error = $_.Exception.Message } | ConvertTo-Json -Compress
                        $outputBytes = [System.Text.Encoding]::UTF8.GetBytes($json)
                    }
                }
                "/api/export-csv" {
                    $lastPing = [DateTime]::UtcNow
                    try {
                        $procName = $request.QueryString["proc"]
                        $data = Invoke-StoredProcedure -ProcName $procName
                        $csvText = ($data[0] | ForEach-Object { [PSCustomObject]$_ } | ConvertTo-Csv -NoTypeInformation) -join "`r`n"
                        
                        $contentType = "text/csv; charset=utf-8"
                        $response.AddHeader("Content-Disposition", "attachment; filename=`"export.csv`"")
                        $outputBytes = [System.Text.Encoding]::UTF8.GetBytes($csvText)
                    } catch {
                        Write-DebugLog "ERROR in /api/export-csv: $($_.Exception.Message)"
                        $response.StatusCode = 500
                        $outputBytes = [System.Text.Encoding]::UTF8.GetBytes($_.Exception.Message)
                    }
                }
                default {
                    Write-DebugLog "404 Not Found: $path"
                    $response.StatusCode = 404
                    $outputBytes = [System.Text.Encoding]::UTF8.GetBytes('{"error":"Not Found"}')
                }
            }

            $response.ContentType = $contentType
            $response.ContentLength64 = $outputBytes.Length
            if ($outputBytes.Length -gt 0) {
                $response.OutputStream.Write($outputBytes, 0, $outputBytes.Length)
            }
            $response.Close()

            if ($shouldExit) { break }
        }

        if (([DateTime]::UtcNow - $lastPing).TotalSeconds -gt $timeoutSeconds) {
            Write-DebugLog "Heartbeat timeout reached. Exiting."
            break
        }
    }
} finally {
    $listener.Stop()
    $listener.Close()
}

