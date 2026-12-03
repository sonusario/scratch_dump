<#
.SYNOPSIS
  Self-sign an exe with a code-signing certificate that lives only on this PC.

.EXAMPLE
  .\scripts\sign.ps1 -Exe .\hello.exe            # sign (cert not trusted yet)
  .\scripts\sign.ps1 -Exe .\hello.exe -Trust     # also trust the cert for your user
  .\scripts\sign.ps1 -Exe .\hello.exe -TimestampServer http://timestamp.digicert.com
#>
param(
    [string]$Exe = ".\hello.exe",
    [string]$Subject = "CN=Handmade PE Test",
    [string]$TimestampServer = "",
    [switch]$Trust
)
$ErrorActionPreference = "Stop"

# 1. Reuse the newest cert with this subject, or make a new one.
$cert = Get-ChildItem Cert:\CurrentUser\My -CodeSigningCert |
    Where-Object Subject -eq $Subject |
    Sort-Object NotAfter -Descending |
    Select-Object -First 1
if (-not $cert) {
    $cert = New-SelfSignedCertificate `
        -Type CodeSigningCert `
        -Subject $Subject `
        -CertStoreLocation Cert:\CurrentUser\My `
        -KeyAlgorithm RSA -KeyLength 3072 `
        -HashAlgorithm SHA256 `
        -NotAfter (Get-Date).AddYears(2)
    Write-Host "Created certificate $($cert.Thumbprint)"
} else {
    Write-Host "Reusing certificate $($cert.Thumbprint)"
}

# 2. Optionally trust it for the current user. Adding to Root shows a Windows
#    security prompt; say Yes. TrustedPublisher stops "unknown publisher"
#    prompts for scripts and installers signed with this cert on THIS PC only.
if ($Trust) {
    $cer = Join-Path $env:TEMP "handmade-pe.cer"
    Export-Certificate -Cert $cert -FilePath $cer | Out-Null
    Import-Certificate -FilePath $cer -CertStoreLocation Cert:\CurrentUser\Root | Out-Null
    Import-Certificate -FilePath $cer -CertStoreLocation Cert:\CurrentUser\TrustedPublisher | Out-Null
    Remove-Item $cer
    Write-Host "Trusted the certificate for $env:USERNAME"
}

# 3. Sign. This appends a PKCS#7 blob to the end of the file, fills in the
#    PE Security data directory, and recomputes the PE CheckSum.
$params = @{
    FilePath      = (Resolve-Path $Exe).Path
    Certificate   = $cert
    HashAlgorithm = "SHA256"
}
if ($TimestampServer) { $params.TimestampServer = $TimestampServer }
Set-AuthenticodeSignature @params | Out-Null

# 4. Show the result. "Valid" once trusted; "UnknownError ... root certificate
#    which is not trusted" means it IS signed, just not trusted yet.
Get-AuthenticodeSignature $params.FilePath |
    Format-List Status, StatusMessage, @{n = "Signer"; e = { $_.SignerCertificate.Subject } }
