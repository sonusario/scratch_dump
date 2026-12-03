<#
.SYNOPSIS
  Create a self-signed code-signing certificate (if needed), then sign,
  timestamp, and verify a Windows executable.

.DESCRIPTION
  For internal/development use only. A self-signed certificate is trusted only
  on machines where you have deliberately installed it (see -InstallTrust).
  It does not make a binary appear vendor-signed to the public and should not
  be used to bypass SmartScreen for anyone else.

.EXAMPLE
  .\sign.ps1 -ExePath .\target\release\payload.exe

.EXAMPLE
  .\sign.ps1 -ExePath .\out.exe -Subject "CN=Acme Internal Tools" -InstallTrust
#>
param(
    [Parameter(Mandatory = $true)] [string] $ExePath,
    [string] $Subject = "CN=My Dev Code Signing",
    [string] $TimestampUrl = "http://timestamp.digicert.com",
    [switch] $InstallTrust   # also add the cert to LocalMachine Root + TrustedPublisher (admin)
)

$ErrorActionPreference = 'Stop'

if (-not (Test-Path $ExePath)) { throw "Executable not found: $ExePath" }

# 1. Reuse an existing cert with this subject, or create one.
$cert = Get-ChildItem Cert:\CurrentUser\My |
        Where-Object { $_.Subject -eq $Subject -and $_.HasPrivateKey } |
        Sort-Object NotAfter -Descending | Select-Object -First 1

if (-not $cert) {
    Write-Host "Creating self-signed code-signing certificate: $Subject"
    $cert = New-SelfSignedCertificate `
        -Type CodeSigningCert `
        -Subject $Subject `
        -KeyAlgorithm RSA -KeyLength 2048 `
        -HashAlgorithm SHA256 `
        -CertStoreLocation Cert:\CurrentUser\My `
        -NotAfter (Get-Date).AddYears(3)
} else {
    Write-Host "Reusing certificate $($cert.Thumbprint)"
}

# 2. Locate signtool from the installed Windows SDK.
$signtool = Get-ChildItem "C:\Program Files (x86)\Windows Kits\10\bin\*\x64\signtool.exe" -ErrorAction SilentlyContinue |
            Sort-Object FullName -Descending | Select-Object -First 1 -ExpandProperty FullName
if (-not $signtool) { throw "signtool.exe not found. Install the Windows 10/11 SDK." }

# 3. Optionally establish trust on THIS machine (deliberate, per-machine).
if ($InstallTrust) {
    $cer = Join-Path $env:TEMP "codesign_pub.cer"
    Export-Certificate -Cert $cert -FilePath $cer | Out-Null
    Write-Host "Installing public cert into LocalMachine Root + TrustedPublisher (requires admin)..."
    Import-Certificate -FilePath $cer -CertStoreLocation Cert:\LocalMachine\Root | Out-Null
    Import-Certificate -FilePath $cer -CertStoreLocation Cert:\LocalMachine\TrustedPublisher | Out-Null
    Remove-Item $cer -ErrorAction SilentlyContinue
}

# 4. Sign + timestamp.
Write-Host "Signing $ExePath ..."
& $signtool sign /sha1 $cert.Thumbprint /fd SHA256 /tr $TimestampUrl /td SHA256 $ExePath
if ($LASTEXITCODE -ne 0) { throw "signtool sign failed ($LASTEXITCODE)" }

# 5. Verify.
Write-Host "Verifying ..."
& $signtool verify /pa /v $ExePath
Get-AuthenticodeSignature $ExePath | Format-List Status, StatusMessage, SignerCertificate
