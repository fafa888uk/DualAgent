# DualAgent CI build script (Windows) - free GitHub-hosted runners only.
# Detects the project stack actually present and builds it. Never fabricates artifacts.
param(
  [string]$Platform = "windows-x64",   # windows-x64
  [string]$Component = "app"           # app | bridge
)
$ErrorActionPreference = "Continue"
$Dist = Join-Path $env:GITHUB_WORKSPACE "dist"
if (-not $env:GITHUB_WORKSPACE) { $Dist = Join-Path $PWD "dist" }
New-Item -ItemType Directory -Force -Path $Dist | Out-Null
$Report = Join-Path $Dist "detection-$Platform-$Component.txt"
"platform=$Platform component=$Component`ndate=$([DateTime]::UtcNow.ToString('s'))Z`ncommit=$env:GITHUB_SHA" | Out-File $Report -Encoding utf8
Get-ChildItem | Out-String | Add-Content $Report

$built = $false

# .NET solution / project
$sln = Get-ChildItem -Recurse -Depth 2 -Filter *.sln | Select-Object -First 1
$csproj = Get-ChildItem -Recurse -Depth 3 -Filter *.csproj | Select-Object -First 1
if (-not $built -and ($sln -or $csproj)) {
  "dotnet project detected" | Add-Content $Report
  $target = if ($sln) { $sln.FullName } else { $csproj.FullName }
  dotnet publish $target -c Release -r win-x64 --self-contained false -o $Dist
  if ($LASTEXITCODE -ne 0) { exit 1 }
  $built = $true
}

# Go
if (-not $built -and (Test-Path go.mod)) {
  "Go module detected" | Add-Content $Report
  $env:GOOS = "windows"; $env:GOARCH = "amd64"; $env:CGO_ENABLED = "0"
  go build -trimpath -ldflags "-s -w" -o (Join-Path $Dist "DualAgent-$Component-$Platform.exe") .
  if ($LASTEXITCODE -ne 0) { exit 1 }
  $built = $true
}

# Rust
if (-not $built -and (Test-Path Cargo.toml)) {
  "Rust crate detected" | Add-Content $Report
  cargo build --release
  if ($LASTEXITCODE -ne 0) { exit 1 }
  Copy-Item "target/release/*.exe" $Dist -ErrorAction SilentlyContinue
  $built = $true
}

# Node
if (-not $built -and (Test-Path package.json)) {
  "Node project detected" | Add-Content $Report
  if (Test-Path package-lock.json) { npm ci } else { npm install }
  npm run build --if-present
  if ($LASTEXITCODE -ne 0) { exit 1 }
  $built = $true
}

# MSBuild (native / Inno Setup installer script present -> build installer if iscc available)
$iss = Get-ChildItem -Recurse -Depth 3 -Filter *.iss | Select-Object -First 1
if ($iss -and (Get-Command iscc -ErrorAction SilentlyContinue)) {
  "Inno Setup script detected: $($iss.FullName)" | Add-Content $Report
  iscc $iss.FullName
}

if (-not $built) {
  "NO_BUILDABLE_TARGET: no dotnet/Go/Rust/Node target detected for $Platform/$Component yet. Expected before Codex source sync; no artifact fabricated." | Add-Content $Report
}
exit 0
