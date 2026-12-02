# Build and verify the DualAgent Windows client on a standard hosted runner.
# Muse takeover fix for Issue #5: the portable ZIP must ship the Bridge binary.
# Changes vs main dec5409 version are marked with [issue-5].
$ErrorActionPreference = 'Stop'
$root = Resolve-Path (Join-Path $PSScriptRoot '../..')
Set-Location $root
$output = if ($env:DUALAGENT_ARTIFACT_DIR) { $env:DUALAGENT_ARTIFACT_DIR } else { Join-Path $root 'release-dist' }
New-Item -ItemType Directory -Force -Path $output | Out-Null

# Stage the matching Bridge binary as an app resource so the installer and
# portable build ship a working one-click local Bridge (v0.1.1+).
New-Item -ItemType Directory -Force -Path 'src-tauri/resources/bridge' | Out-Null
Push-Location bridge
go build -trimpath -o ../src-tauri/resources/bridge/dualagent-bridge.exe .
if ($LASTEXITCODE -ne 0) { throw 'Bridge build for bundling failed' }
Pop-Location
$bridgeBinary = Join-Path $root 'src-tauri/resources/bridge/dualagent-bridge.exe'
if (-not (Test-Path -LiteralPath $bridgeBinary -PathType Leaf)) { throw 'Staged Bridge binary is missing after build' } # [issue-5]

npm.cmd run tauri -- build --target x86_64-pc-windows-msvc --bundles nsis --ci
if ($LASTEXITCODE -ne 0) { throw 'Tauri Windows build failed' }

$target = Join-Path $root 'src-tauri/target/x86_64-pc-windows-msvc/release'
$installers = @(Get-ChildItem (Join-Path $target 'bundle/nsis') -Filter '*-setup.exe' -File)
if ($installers.Count -ne 1) { throw "Expected one NSIS installer, found $($installers.Count)" }
$executable = Join-Path $target 'multi-agent-account-manager.exe'
if (-not (Test-Path -LiteralPath $executable -PathType Leaf)) { throw 'The client executable is missing' }

$reader = [IO.BinaryReader]::new([IO.File]::OpenRead($executable))
try {
  if ($reader.ReadUInt16() -ne 0x5A4D) { throw 'The client has no DOS executable header' }
  $reader.BaseStream.Position = 0x3c
  $offset = $reader.ReadUInt32()
  $reader.BaseStream.Position = $offset
  if ($reader.ReadUInt32() -ne 0x4550 -or $reader.ReadUInt16() -ne 0x8664) {
    throw 'The client is not an x64 Windows PE executable'
  }
} finally {
  $reader.Dispose()
}

Copy-Item -LiteralPath $installers[0].FullName -Destination (Join-Path $output 'dualagent-windows-x64-setup.exe')

# [issue-5] Stage the portable layout explicitly instead of archiving the bare
# client exe. The Tauri resource layout (resources/bridge/*) only exists after
# installation; a raw portable exe has no resource directory next to it, so the
# Bridge binary must travel inside the ZIP itself. It is placed at every
# location the client probes for a bundled Bridge:
#   <root>/dualagent-bridge.exe            (next to the client exe)
#   <root>/bridge/dualagent-bridge.exe
#   <root>/resources/bridge/dualagent-bridge.exe  (installer resource layout)
$portableStage = Join-Path $output 'portable-stage'
if (Test-Path -LiteralPath $portableStage) { Remove-Item -LiteralPath $portableStage -Recurse -Force }
New-Item -ItemType Directory -Force -Path $portableStage | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $portableStage 'bridge') | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $portableStage 'resources/bridge') | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $portableStage 'docs') | Out-Null
Copy-Item -LiteralPath $executable -Destination (Join-Path $portableStage 'multi-agent-account-manager.exe')
Copy-Item -LiteralPath 'LICENSE' -Destination (Join-Path $portableStage 'LICENSE')
Copy-Item -LiteralPath 'NOTICE' -Destination (Join-Path $portableStage 'NOTICE')
Copy-Item -LiteralPath 'docs/INSTALL.md' -Destination (Join-Path $portableStage 'docs/INSTALL.md')
Copy-Item -LiteralPath $bridgeBinary -Destination (Join-Path $portableStage 'dualagent-bridge.exe')
Copy-Item -LiteralPath $bridgeBinary -Destination (Join-Path $portableStage 'bridge/dualagent-bridge.exe')
Copy-Item -LiteralPath $bridgeBinary -Destination (Join-Path $portableStage 'resources/bridge/dualagent-bridge.exe')
$portableZip = Join-Path $output 'dualagent-windows-x64-portable.zip'
Compress-Archive -Path (Join-Path $portableStage '*') -DestinationPath $portableZip -Force

# [issue-5] Assert on the FINAL archive, not the staging directory: reopen the
# ZIP and require the Bridge binary to be present, so a future packaging
# regression fails the build instead of shipping a broken portable package.
Add-Type -AssemblyName System.IO.Compression.FileSystem
$archive = [IO.Compression.ZipFile]::OpenRead($portableZip)
try {
  $entries = @($archive.Entries | ForEach-Object { $_.FullName -replace '\\', '/' })
  if ($entries -notcontains 'dualagent-bridge.exe') { throw 'Portable ZIP is missing dualagent-bridge.exe (Issue #5 regression)' }
  if ($entries -notcontains 'multi-agent-account-manager.exe') { throw 'Portable ZIP is missing the client executable' }
} finally {
  $archive.Dispose()
}
Remove-Item -LiteralPath $portableStage -Recurse -Force
