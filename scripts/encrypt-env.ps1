# Encrypt a plaintext .env into the format the app decrypts automatically.
#
# Format (same as src-tauri/src/secret.rs):
#   WMSENC1:<base64 of DPAPI blob>
#   - DPAPI scope: CurrentUser (key derived by Windows from current user + machine, never stored)
#   - extra entropy: UTF-8 bytes of "wms-config-v1" (binds the blob to this app)
#
# Must run under Windows PowerShell 5.1 (pwsh 7 has no ProtectedData).
# The output is bound to THIS user on THIS machine: it cannot be copied to another
# machine or user account. Generate it on each machine that needs it.
#
# Usage:
#   powershell -NoProfile -ExecutionPolicy Bypass -File scripts\encrypt-env.ps1 `
#     -Source .env -Dest .env.enc
param(
  [Parameter(Mandatory)][string]$Source,
  [Parameter(Mandatory)][string]$Dest
)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Security

$plain = [System.IO.File]::ReadAllBytes($Source)
$entropy = [System.Text.Encoding]::UTF8.GetBytes('wms-config-v1')

$blob = [System.Security.Cryptography.ProtectedData]::Protect(
  $plain,
  $entropy,
  [System.Security.Cryptography.DataProtectionScope]::CurrentUser
)
$out = 'WMSENC1:' + [Convert]::ToBase64String($blob)
[System.IO.File]::WriteAllText($Dest, $out, (New-Object System.Text.UTF8Encoding($false)))

# Self check: decrypting must return the original bytes exactly.
$back = [System.Security.Cryptography.ProtectedData]::Unprotect(
  [Convert]::FromBase64String($out.Substring(8)),
  $entropy,
  [System.Security.Cryptography.DataProtectionScope]::CurrentUser
)
if ($back.Length -ne $plain.Length) { throw 'roundtrip length mismatch' }
for ($i = 0; $i -lt $plain.Length; $i++) {
  if ($back[$i] -ne $plain[$i]) { throw ('roundtrip byte mismatch at ' + $i) }
}

Write-Host ('written: ' + $Dest)
Write-Host ('plain bytes: ' + $plain.Length + ' -> cipher bytes: ' + (Get-Item $Dest).Length)
Write-Host 'roundtrip: OK'
