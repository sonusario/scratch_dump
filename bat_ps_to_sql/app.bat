<# :
@echo off
start "" /min powershell -NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -Command "Invoke-Expression ([System.IO.File]::ReadAllText('%~f0'))"
exit /b
#>

# ==============================================================================
# 1. CONFIGURATION
# ==============================================================================
$SqlServer = "YOUR_SERVER_NAME"
$Database  = "YOUR_DB_NAME"

# Optional: Whitelist allowed stored procedures for extra security
$AllowedProcs = @("dbo.usp_GetAppView", "dbo.usp_SaveRecord", "dbo.usp_GetUserData")

Add-Type -AssemblyName System.Data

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
        throw "Stored procedure '$ProcName' is not in the allowed list."
    }

    $connStr = "Server=$SqlServer;Database=$Database;Integrated Security=True;TrustServerCertificate=True;"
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

    # Convert all result sets into clean arrays of hashtables for JSON serialization
    $resultSets = @()
    foreach ($table in $dataset.Tables) {
        $rows = @()
        foreach ($r in $table.Rows) {
            $obj = @{}
            foreach ($col in $table.Columns) {
                $obj[$col.ColumnName] = if ($r[$col] -is [DBNull]) { $null } else { $r[$col] }
            }
            $rows += $obj
        }
        $resultSets += ,$rows
    }
    return $resultSets
}

# ==============================================================================
# 4. INITIAL HTML / CSS / JS SHELL
# ==============================================================================
$HtmlShell = @"
<!DOCTYPE html>
<html lang="en">
<head>
    <meta charset="utf-8">
    <title>Internal SQL App</title>
    <style>
        body { font-family: system-ui, -apple-system, sans-serif; margin: 2rem; background: #f4f6f8; color: #1f2937; }
        .card { background: #fff; padding: 1.5rem; border-radius: 8px; box-shadow: 0 1px 3px rgba(0,0,0,0.1); max-width: 900px; margin: auto; }
        button { background: #2563eb; color: #fff; border: none; padding: 0.5rem 1rem; border-radius: 4px; cursor: pointer; margin-right: 0.5rem; }
        button:hover { background: #1d4ed8; }
        pre { background: #1e293b; color: #f8fafc; padding: 1rem; border-radius: 6px; overflow-x: auto; }
    </style>
</head>
<body>
    <div class="card">
        <h2>Internal SQL Server App</h2>
        <div>
            <button onclick="loadView('Home')">Load SQL View</button>
            <button onclick="testProc()">Run Sample Proc</button>
        </div>
        <hr style="margin: 1rem 0; border: 0; border-top: 1px solid #e5e7eb;">
        <!-- Dynamic DOM container populated from SQL Server -->
        <div id="dynamic-container">
            <p>Ready. Closing this browser tab will automatically close the background server.</p>
        </div>
        <pre id="debug-log"></pre>
    </div>

    <script>
        // 1. Heartbeat: Keeps the PowerShell backend alive while tab is open
        setInterval(() => {
            fetch('/api/ping').catch(() => {});
        }, 3000);

        // 2. Helper to call any whitelisted SQL Stored Procedure
        async function callProc(procName, params = {}) {
            const res = await fetch('/api/exec', {
                method: 'POST',
                headers: { 'Content-Type': 'application/json' },
                body: JSON.stringify({ proc: procName, params })
            });
            const json = await res.json();
            if (!res.ok) throw new Error(json.error || 'Server error');
            return json.data; // Array of result sets
        }

        // 3. Load HTML + JS dynamically from SQL Server and inject into DOM
        async function loadView(viewName) {
            try {
                // Expects stored proc returning columns: HtmlBody, ClientScript
                const sets = await callProc('dbo.usp_GetAppView', { ViewName: viewName });
                const view = sets[0]?.[0];
                if (!view) return;

                const container = document.getElementById('dynamic-container');
                container.innerHTML = view.HtmlBody || '';

                // Execute any dynamic JS returned with the view
                if (view.ClientScript) {
                    const scriptFn = new Function(view.ClientScript);
                    scriptFn();
                }
            } catch (err) {
                document.getElementById('debug-log').textContent = err.message;
            }
        }

        async function testProc() {
            try {
                const data = await callProc('dbo.usp_GetUserData', { IncludeRoles: 1 });
                document.getElementById('debug-log').textContent = JSON.stringify(data, null, 2);
            } catch (err) {
                document.getElementById('debug-log').textContent = err.message;
            }
        }
    </script>
</body>
</html>
"@

# ==============================================================================
# 5. ASYNC HTTP LISTENER WITH HEARTBEAT WATCHDOG
# ==============================================================================
$listener = New-Object System.Net.HttpListener
$listener.Prefixes.Add($Prefix)
$listener.Start()

# Open default browser
Start-Process $Prefix

$lastPing = [DateTime]::UtcNow
$timeoutSeconds = 8
$contextTask = $listener.GetContextAsync()

try {
    while ($listener.IsListening) {
        # Wait up to 1 second for an incoming HTTP request
        if ($contextTask.Wait(1000)) {
            $context  = $contextTask.Result
            $contextTask = $listener.GetContextAsync() # Queue next listener immediately

            $request  = $context.Request
            $response = $context.Response
            $path     = $request.Url.AbsolutePath

            $contentType = "application/json; charset=utf-8"
            $outputText  = ""

            switch ($path) {
                "/" {
                    $contentType = "text/html; charset=utf-8"
                    $outputText  = $HtmlShell
                }
                "/api/ping" {
                    $lastPing   = [DateTime]::UtcNow
                    $outputText = '{"status":"ok"}'
                }
                "/api/exec" {
                    $lastPing = [DateTime]::UtcNow
                    try {
                        $reader = New-Object System.IO.StreamReader($request.InputStream, $request.ContentEncoding)
                        $body   = $reader.ReadToEnd() | ConvertFrom-Json

                        # Convert PSObject parameters to Hashtable
                        $paramHash = @{}
                        if ($null -ne $body.params) {
                            foreach ($prop in $body.params.PSObject.Properties) {
                                $paramHash[$prop.Name] = $prop.Value
                            }
                        }

                        $data = Invoke-StoredProcedure -ProcName $body.proc -Params $paramHash
                        $outputText = @{ ok = $true; data = $data } | ConvertTo-Json -Depth 10 -Compress
                    } catch {
                        $response.StatusCode = 500
                        $outputText = @{ ok = $false; error = $_.Exception.Message } | ConvertTo-Json -Compress
                    }
                }
                default {
                    $response.StatusCode = 404
                    $outputText = '{"error":"Not Found"}'
                }
            }

            $response.ContentType = $contentType
            $buffer = [System.Text.Encoding]::UTF8.GetBytes($outputText)
            $response.ContentLength64 = $buffer.Length
            $response.OutputStream.Write($buffer, 0, $buffer.Length)
            $response.Close()
        }

        # Check if browser tab was closed (heartbeat missed)
        if (([DateTime]::UtcNow - $lastPing).TotalSeconds -gt $timeoutSeconds) {
            break
        }
    }
} finally {
    $listener.Stop()
    $listener.Close()
}
