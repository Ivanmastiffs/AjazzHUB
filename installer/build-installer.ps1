# Builds the Cygnus setup: the setup program (cygnus-setup) with the
# app appended, compressed. Nothing to install: only cargo and PowerShell.
#
#   powershell -ExecutionPolicy Bypass -File installer\build-installer.ps1
#
# Output: target\installer\Cygnus-Setup-<version>.exe
#
# Layout of the setup file (read by src/setup/install.rs): the setup
# program, the app as raw deflate, the app's size and the compressed size
# (u64 little endian each), then the 8 bytes "CYGNUSPK".
#
# The programs are built with the C runtime linked statically, so the
# target PC needs no Visual C++ Redistributable. A separate target folder
# leaves the normal build cache alone. The folder of who builds is not
# written in the programs, which keep the paths of the sources for errors.

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

$version = (Select-String -Path Cargo.toml -Pattern '^version\s*=\s*"([^"]+)"').Matches[0].Groups[1].Value
$out = Join-Path $root 'target\installer'
$setup = Join-Path $out "Cygnus-Setup-$version.exe"

Write-Host "Build Cygnus $version..."
$env:CARGO_ENCODED_RUSTFLAGS = @(
    '-C', 'target-feature=+crt-static',
    "--remap-path-prefix=$env:USERPROFILE=home"
) -join [char]0x1f
cargo build -p app --release --bins --target-dir $out
if ($LASTEXITCODE -ne 0) { throw 'cargo build non riuscito' }
Remove-Item Env:CARGO_ENCODED_RUSTFLAGS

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
    $magic = [Text.Encoding]::ASCII.GetBytes('CYGNUSPK')
    $file.Write($magic, 0, 8)
}
finally {
    $file.Dispose()
}
$size = (Get-Item $setup).Length / 1MB
Write-Host ("Pronto: {0} ({1:N1} MB)" -f $setup, $size)
