# Build and verify the DualAgent Windows client on a standard hosted runner.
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
Compress-Archive -LiteralPath @($executable, 'LICENSE', 'NOTICE', 'docs/INSTALL.md') -DestinationPath (Join-Path $output 'dualagent-windows-x64-portable.zip') -Force
