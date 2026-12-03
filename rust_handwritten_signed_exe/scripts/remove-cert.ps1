<#
.SYNOPSIS
  Remove the tutorial's self-signed certificate from every CurrentUser store it was put in.
#>
param([string]$Subject = "CN=Handmade PE Test")
$ErrorActionPreference = "Stop"
foreach ($store in "My", "Root", "TrustedPublisher") {
    Get-ChildItem "Cert:\CurrentUser\$store" |
        Where-Object Subject -eq $Subject |
        ForEach-Object {
            Write-Host "Removing $($_.Thumbprint) from CurrentUser\$store"
            Remove-Item $_.PSPath   # Root removal shows a Windows prompt
        }
}
