
-- 1. Table to store dynamic HTML & JS views
CREATE TABLE dbo.AppViews (
    ViewName     VARCHAR(100) PRIMARY KEY,
    HtmlBody     NVARCHAR(MAX) NOT NULL,
    ClientScript NVARCHAR(MAX) NULL,
    LastUpdated  DATETIME2 DEFAULT SYSUTCDATETIME()
);
GO

-- 2. Stored Procedure to fetch a view by name
CREATE OR ALTER PROCEDURE dbo.usp_GetAppView
    @ViewName VARCHAR(100)
AS
BEGIN
    SET NOCOUNT ON;
    SELECT ViewName, HtmlBody, ClientScript
    FROM dbo.AppViews
    WHERE ViewName = @ViewName;
END;
GO

-- 3. Sample Data Stored Procedure (Demonstrates Windows Auth & Multi-Row Return)
CREATE OR ALTER PROCEDURE dbo.usp_GetUserData
    @FilterDept VARCHAR(50) = NULL
AS
BEGIN
    SET NOCOUNT ON;
    -- Example query returning current Windows login and sample records
    SELECT 
        SYSTEM_USER AS CurrentWindowsUser,
        GETDATE()   AS QueryTimestamp,
        ISNULL(@FilterDept, 'All') AS DepartmentFilter,
        101 AS RecordId, 'Active' AS Status
    UNION ALL
    SELECT 
        SYSTEM_USER,
        GETDATE(),
        ISNULL(@FilterDept, 'All'),
        102, 'Pending';
END;
GO

-- 4. Insert a sample dynamic view into SQL Server
INSERT INTO dbo.AppViews (ViewName, HtmlBody, ClientScript)
VALUES (
    'Home',
    N'<h3>Dynamic SQL View Loaded!</h3>
      <p>This HTML came directly from <code>dbo.AppViews</code>.</p>
      <input type="text" id="deptInput" placeholder="Department (e.g., IT)" />
      <button onclick="runDynamicQuery()">Fetch &amp; Export CSV</button>
      <div id="gridArea" style="margin-top:1rem;"></div>',
    N'window.runDynamicQuery = async function() {
        const dept = document.getElementById("deptInput").value || null;
        const sets = await callProc("dbo.usp_GetUserData", { FilterDept: dept });
        const rows = sets[0] || [];
        
        // Render simple HTML table
        if (rows.length > 0) {
            const cols = Object.keys(rows[0]);
            let html = "<table border=\"1\" cellpadding=\"6\" style=\"border-collapse:collapse; width:100%;\"><tr>" 
                     + cols.map(c => `<th>${c}</th>`).join("") + "</tr>";
            rows.forEach(r => {
                html += "<tr>" + cols.map(c => `<td>${r[c] ?? ""}</td>`).join("") + "</tr>";
            });
            html += "</table><br><button id=\"btnCsv\">Download as CSV</button>";
            document.getElementById("gridArea").innerHTML = html;
            
            document.getElementById("btnCsv").onclick = () => exportCsv("user_data.csv", rows);
        }
    };'
);
GO
