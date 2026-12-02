param([Parameter(Mandatory)][string]$Archive,[Parameter(Mandatory)][string]$Label)
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_OS -ne 'Windows') { throw 'Only use an ephemeral Windows CI desktop; never run against personal profiles.' }
Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Windows.Forms
Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class WorkspaceWin {
  [StructLayout(LayoutKind.Sequential)] public struct R { public int Left, Top, Right, Bottom; }
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int mode);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h,int x,int y,int w,int t,bool paint);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
}
"@
[void][WorkspaceWin]::SetProcessDPIAware()
$out = Join-Path $PWD 'ui-evidence'
New-Item -ItemType Directory -Force $out | Out-Null
$folder = Join-Path $env:RUNNER_TEMP "ui-run-$Label"
Expand-Archive -LiteralPath $Archive -DestinationPath $folder
$exe = Get-Item -LiteralPath (Join-Path $folder 'multi-agent-account-manager.exe')
$watch=[Diagnostics.Stopwatch]::StartNew()
$listener=[Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback,0)
$listener.Start(); $port=$listener.LocalEndpoint.Port; $listener.Stop()
# [takeover D3] Probe the WebView2 Runtime before launch and keep the evidence,
# so a missing Runtime is distinguishable from an application failure.
$wv2 = Get-ItemProperty -LiteralPath 'HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}' -ErrorAction SilentlyContinue
$edge = Get-ItemProperty -LiteralPath 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\msedge.exe' -ErrorAction SilentlyContinue
[pscustomobject]@{
  webview2RuntimeVersion = $wv2.pv
  edgePath = $edge.'(default)'
  os = [Environment]::OSVersion.VersionString
  psVersion = $PSVersionTable.PSVersion.ToString()
} | ConvertTo-Json | Set-Content (Join-Path $out "$Label-environment.json")
if (-not $wv2.pv) { throw 'WebView2 Runtime not installed on this runner (registry pv missing)' }
$p=Start-Process -FilePath $exe.FullName -WorkingDirectory $folder -PassThru -Environment @{ WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS="--remote-debugging-address=127.0.0.1 --remote-debugging-port=$port"; WEBVIEW2_USER_DATA_FOLDER=(Join-Path $folder 'empty-webview-profile') }
try {
    do { Start-Sleep -Milliseconds 80; $p.Refresh(); if ($p.HasExited) {throw "Application exited: $($p.ExitCode)"} }
    until ($p.MainWindowHandle -ne 0 -or $watch.Elapsed.TotalSeconds -gt 75)
    $ms=$watch.ElapsedMilliseconds; $h=$p.MainWindowHandle
    if($h -eq 0){throw 'No native application window'}
    # [takeover D3] Verify the CDP debugging port actually listens before the
    # node evidence script runs; if it never listens while the Runtime exists,
    # the app-side WebView2 environment did not honour the injected arguments.
    $portDeadline = (Get-Date).AddSeconds(30)
    $listening = $false
    while ((Get-Date) -lt $portDeadline) {
      $client = [Net.Sockets.TcpClient]::new()
      try { $client.Connect([Net.IPAddress]::Loopback, $port); $listening = $true; break }
      catch { Start-Sleep -Milliseconds 250 } finally { $client.Dispose() }
    }
    "$Label cdp-port-listening=$listening port=$port" | Add-Content (Join-Path $out "$Label-environment.json")
    [void][WorkspaceWin]::ShowWindow($h,9)
    $screen=[Windows.Forms.Screen]::PrimaryScreen.Bounds
    foreach($size in @(@(1050,740),@(800,600))){
      $width=[Math]::Min($size[0],$screen.Width-16); $height=[Math]::Min($size[1],$screen.Height-16)
      [void][WorkspaceWin]::MoveWindow($h,4,4,$width,$height,$true)
      [void][WorkspaceWin]::SetForegroundWindow($h)
      Start-Sleep -Seconds 3
      # [takeover D3] Keep the node evidence output on disk instead of
      # discarding it behind a generic throw message.
      $nodeLog = Join-Path $out "$Label-webview-evidence.log"
      node scripts/ui/webview-evidence.mjs $port (Join-Path $out "$Label-WebView2-$width-$height") $Label *>&1 | Tee-Object -FilePath $nodeLog
      if($LASTEXITCODE){throw "Could not capture packaged WebView2 content; see $Label-webview-evidence.log"}
      if([WorkspaceWin]::GetForegroundWindow() -ne $h){continue}
      $rect=New-Object WorkspaceWin+R
      if(![WorkspaceWin]::GetWindowRect($h,[ref]$rect)){throw 'No window bounds'}
      $capture=[Drawing.Rectangle]::Intersect($screen,[Drawing.Rectangle]::FromLTRB($rect.Left,$rect.Top,$rect.Right,$rect.Bottom))
      $bitmap=New-Object Drawing.Bitmap $capture.Width,$capture.Height
      $g=[Drawing.Graphics]::FromImage($bitmap)
      try {
        $g.CopyFromScreen($capture.Location,[Drawing.Point]::Empty,$capture.Size)
        $colors=[Collections.Generic.HashSet[int]]::new()
        for($x=25;$x -lt $bitmap.Width-10;$x+=11){for($y=55;$y -lt $bitmap.Height-10;$y+=11){[void]$colors.Add($bitmap.GetPixel($x,$y).ToArgb())}}
        if($colors.Count -lt 8){Write-Output 'Window frame unavailable; retained verified WebView2 capture.'; continue}
        $bitmap.Save((Join-Path $out "$Label-$width-$height.png"),[Drawing.Imaging.ImageFormat]::Png)
      } finally {$g.Dispose();$bitmap.Dispose()}
    }
    [pscustomobject]@{label=$Label;metric='process start to first nonzero main window handle (not interactive)';ms=$ms;archiveSHA256=(Get-FileHash -LiteralPath $Archive).Hash;screen=$screen.ToString()} | ConvertTo-Json | Set-Content (Join-Path $out "$Label.json")
} finally { if(!$p.HasExited){Stop-Process -InputObject $p -Force} }
