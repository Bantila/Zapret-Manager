param([string]$OutputDir = 'dist')
$ErrorActionPreference = 'Stop'
Set-Location "$PSScriptRoot\.."
& .\tools\prepare.ps1
& .\tools\build-env.cmd build --release --locked
if ($LASTEXITCODE -ne 0) {throw 'Build failed'}
New-Item -ItemType Directory -Force $OutputDir | Out-Null
$exe = Join-Path $OutputDir 'Zapret Manager.exe'
Copy-Item -LiteralPath 'src-tauri\target\release\zapret-manager.exe' -Destination $exe -Force
Copy-Item -LiteralPath README.md,THIRD-PARTY.txt,'.local\mihomo-license.txt' -Destination $OutputDir -Force
Add-Type -AssemblyName System.IO.Compression.FileSystem
$zip = [IO.Compression.ZipFile]::OpenRead((Resolve-Path .local\Xray-core.zip).Path)
try {
    [IO.Compression.ZipFileExtensions]::ExtractToFile($zip.GetEntry('LICENSE'), (Join-Path (Resolve-Path $OutputDir).Path 'xray-license.txt'), $true)
    [IO.Compression.ZipFileExtensions]::ExtractToFile($zip.GetEntry('LICENSE-Wintun'), (Join-Path (Resolve-Path $OutputDir).Path 'wintun-license.txt'), $true)
} finally { $zip.Dispose() }
Copy-Item -LiteralPath 'ROUTING.md' -Destination $OutputDir -Force
Get-FileHash $exe
