# Builds the Cygnus setup: the setup program (cygnus-setup) with the
# app appended, compressed. Nothing to install: only cargo and PowerShell.
#
#   powershell -ExecutionPolicy Bypass -File installer\build-installer.ps1
#
# Output: target\installer\Cygnus-Setup-<version>.exe, and the same file as
# AJAZZ-HUB-Setup-<version>.exe: versions up to 1.0.9 update only from that
# name. A release needs both.
#
# Layout of the setup file (read by src/setup/install.rs): the setup
# program, the app as raw deflate, the app's size and the compressed size
# (u64 little endian each), then the 8 bytes "AJZHUBPK".
#
# The programs are built with the C runtime linked statically, so the
# target PC needs no Visual C++ Redistributable. A separate target folder
# leaves the normal build cache alone.

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

$version = (Select-String -Path Cargo.toml -Pattern '^version\s*=\s*"([^"]+)"').Matches[0].Groups[1].Value
$out = Join-Path $root 'target\installer'
$setup = Join-Path $out "Cygnus-Setup-$version.exe"
$oldName = Join-Path $out "AJAZZ-HUB-Setup-$version.exe"

Write-Host "Build Cygnus $version..."
$env:RUSTFLAGS = '-C target-feature=+crt-static'
cargo build -p hub-app --release --bins --target-dir $out
if ($LASTEXITCODE -ne 0) { throw 'cargo build non riuscito' }
Remove-Item Env:RUSTFLAGS

$app = [IO.File]::ReadAllBytes((Join-Path $out 'release\cygnus.exe'))
$stub = [IO.File]::ReadAllBytes((Join-Path $out 'release\cygnus-setup.exe'))

Write-Host 'Compressione...'
$packed = New-Object IO.MemoryStream
$deflate = New-Object IO.Compression.DeflateStream($packed, [IO.Compression.CompressionLevel]::Optimal)
$deflate.Write($app, 0, $app.Length)
$deflate.Dispose()
$data = $packed.ToArray()

$file = [IO.File]::Create($setup)
try {
    $file.Write($stub, 0, $stub.Length)
    $file.Write($data, 0, $data.Length)
    $file.Write([BitConverter]::GetBytes([UInt64]$app.Length), 0, 8)
    $file.Write([BitConverter]::GetBytes([UInt64]$data.Length), 0, 8)
    $magic = [Text.Encoding]::ASCII.GetBytes('AJZHUBPK')
    $file.Write($magic, 0, 8)
}
finally {
    $file.Dispose()
}
Copy-Item $setup $oldName -Force
$size = (Get-Item $setup).Length / 1MB
Write-Host ("Pronto: {0} ({1:N1} MB)" -f $setup, $size)
