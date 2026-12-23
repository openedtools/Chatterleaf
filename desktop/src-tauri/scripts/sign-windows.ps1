# Signs one file of the Windows build (tauri.windows.conf.json, bundle.windows.signCommand).
# Tauri runs it for the program, the bundled programs and the installer. Without a signing key
# set up on this PC it signs nothing and the build goes on unsigned, as the earlier app's
# installers are. With DigiCert KeyLocker set up (smctl, and DIGICERT_KEYPAIR_ALIAS naming the
# key pair, as for the earlier app), each file is signed and the signature checked.
param(
    [Parameter(Mandatory = $true)]
    [string]$FilePath
)

$alias = $env:DIGICERT_KEYPAIR_ALIAS
if ([string]::IsNullOrWhiteSpace($alias)) {
    Write-Host "Not signed (no DIGICERT_KEYPAIR_ALIAS on this PC): $FilePath"
    exit 0
}

& smctl sign --keypair-alias $alias --input $FilePath
if ($LASTEXITCODE -ne 0) {
    Write-Error "Signing failed ($LASTEXITCODE): $FilePath"
    exit $LASTEXITCODE
}

$status = (Get-AuthenticodeSignature -FilePath $FilePath).Status
if ($status -ne 'Valid') {
    Write-Error "The signature does not check out ($status): $FilePath"
    exit 1
}
Write-Host "Signed: $FilePath"
