/* ===========================================================================
   bat_ps_to_sql (rewrite) -- database setup
   ---------------------------------------------------------------------------
   Key change from the original: views store LAYOUT ONLY. There is no
   ClientScript column shipped to the browser for execution. Interactivity is
   expressed declaratively with data-action / data-view-init attributes that
   map to a fixed client-side registry in app.bat. Write access to this table
   can therefore change what the page shows, but can no longer run arbitrary
   JavaScript in the operator's browser.
   =========================================================================== */

-- 1. Views: markup fragments only.
IF OBJECT_ID('dbo.AppViews', 'U') IS NULL
CREATE TABLE dbo.AppViews (
    ViewName    VARCHAR(100)   NOT NULL PRIMARY KEY,
    HtmlBody    NVARCHAR(MAX)  NOT NULL,
    LastUpdated DATETIME2      NOT NULL DEFAULT SYSUTCDATETIME()
);
GO

-- 2. Fetch a view by name.
CREATE OR ALTER PROCEDURE dbo.usp_GetAppView
    @ViewName VARCHAR(100)
AS
BEGIN
    SET NOCOUNT ON;
    SELECT ViewName, HtmlBody
    FROM dbo.AppViews
    WHERE ViewName = @ViewName;
END;
GO

-- 3. Sample data proc. Demonstrates Windows auth and a multi-row result set.
--    Parameters are declared with real types; the bridge can pass a typed
--    SqlDbType so plan reuse stays stable.
CREATE OR ALTER PROCEDURE dbo.usp_GetUserData
    @FilterDept VARCHAR(50) = NULL
AS
BEGIN
    SET NOCOUNT ON;
    SELECT SYSTEM_USER AS CurrentWindowsUser,
           SYSUTCDATETIME() AS QueryTimestampUtc,
           ISNULL(@FilterDept, 'All') AS DepartmentFilter,
           RecordId, Status
    FROM (VALUES (101, 'Active'), (102, 'Pending')) AS v(RecordId, Status);
END;
GO

-- 4. Seed the Home view. Note: NO script here -- only declarative hooks.
--    data-view-init="userDataGrid" binds the fragment to the named handler;
--    data-run / data-dept / data-grid / data-csv are the elements it wires up.
MERGE dbo.AppViews AS tgt
USING (SELECT 'Home' AS ViewName) AS src
ON tgt.ViewName = src.ViewName
WHEN MATCHED THEN UPDATE SET
    HtmlBody = N'<div data-view-init="userDataGrid">
  <h3>Dynamic SQL View Loaded</h3>
  <p>This markup came from <code>dbo.AppViews</code>. Data is fetched over the token-guarded local bridge.</p>
  <input type="text" data-dept placeholder="Department (e.g., IT)">
  <button data-run>Fetch</button>
  <div data-grid style="margin-top:1rem;"></div>
  <button data-csv style="margin-top:1rem;">Download as CSV</button>
</div>',
    LastUpdated = SYSUTCDATETIME()
WHEN NOT MATCHED THEN INSERT (ViewName, HtmlBody)
VALUES ('Home', N'<div data-view-init="userDataGrid">
  <h3>Dynamic SQL View Loaded</h3>
  <p>This markup came from <code>dbo.AppViews</code>. Data is fetched over the token-guarded local bridge.</p>
  <input type="text" data-dept placeholder="Department (e.g., IT)">
  <button data-run>Fetch</button>
  <div data-grid style="margin-top:1rem;"></div>
  <button data-csv style="margin-top:1rem;">Download as CSV</button>
</div>');
GO

/* ---------------------------------------------------------------------------
   Least-privilege grants (recommended): the app's Windows login should be able
   to EXECUTE only the whitelisted procs, with no direct table rights.

     GRANT EXECUTE ON dbo.usp_GetAppView  TO [DOMAIN\AppUsers];
     GRANT EXECUTE ON dbo.usp_GetUserData TO [DOMAIN\AppUsers];

   The app's AllowedProcs list and these grants are two independent gates;
   keep both in sync.
   --------------------------------------------------------------------------- */
