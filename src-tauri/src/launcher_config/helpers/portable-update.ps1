param(
  [int]$ProcessId,
  [string]$Downloaded,
  [string]$Target,
  [string]$OldExe,
  [string]$Restart,
  [string]$ExpectedHash
)

$ErrorActionPreference = 'Stop'
$staged = Join-Path ([IO.Path]::GetDirectoryName($Target)) ('.saumcl-update-' + [Guid]::NewGuid())
$backup = "$OldExe.previous"
$replaced = $false

try {
  while (Get-Process -Id $ProcessId -ErrorAction SilentlyContinue) {
    Start-Sleep -Milliseconds 200
  }

  [IO.File]::Copy($Downloaded, $staged)
  if ((Get-FileHash -LiteralPath $staged -Algorithm SHA256).Hash -ne $ExpectedHash) {
    throw 'The downloaded launcher failed checksum verification.'
  }

  if ($Target -eq $OldExe) {
    [IO.File]::Replace($staged, $OldExe, $backup)
    $replaced = $true
  } else {
    [IO.File]::Move($staged, $Target)
  }

  if ($Restart -eq '1') {
    Start-Process -FilePath $Target
  }
} catch {
  if ($replaced -and [IO.File]::Exists($backup)) {
    [IO.File]::Replace($backup, $OldExe, $staged)
  }
  if ($Restart -eq '1' -and !(Get-Process -Id $ProcessId -ErrorAction SilentlyContinue)) {
    Start-Process -FilePath $OldExe -ErrorAction SilentlyContinue
  }
  Write-Error $_.Exception.Message -ErrorAction Continue
  exit 1
} finally {
  Remove-Item -LiteralPath $staged -Force -ErrorAction SilentlyContinue
}
