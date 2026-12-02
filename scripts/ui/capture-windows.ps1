# Captures the packaged app's real Windows window on an ephemeral CI desktop.
#
# [v0.3.0 windows-proof] Capture method changed from CDP to native evidence.
# Stage A root cause (run 46916854158, artifact before-environment.json):
#   the WebView2 Runtime WAS installed (157.0.4341.60), the app window WAS
#   created, yet the injected --remote-debugging-port never listened
#   (cdp-port-listening=False). Current WebView2 runtimes do not apply
#   WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS to an app that passes its own
#   browser arguments, and Tauri/WRY always passes defaults, so the variable
#   reached the app process but never the browser process. Phase 1 below
#   re-tests this once per run and records the WebView2 child-process
#   command line (switch names only) as standing evidence.
# Phase 2 therefore verifies the REAL packaged app natively, exactly as
# shipped (no debug port, no production-code change):
#   - Win32 child-window enumeration proves the WebView2 host exists.
#   - UI Automation reads the live accessibility tree (page-content proof).
#   - PrintWindow (PW_RENDERFULLCONTENT) captures the window, with a
#     CopyFromScreen fallback; every capture is pixel-checked.
# The old CDP driver (webview-evidence.mjs) is kept for history only.
param([Parameter(Mandatory)][string]$Archive,[Parameter(Mandatory)][string]$Label)
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_OS -ne 'Windows') { throw 'Only use an ephemeral Windows CI desktop; never run against personal profiles.' }
Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
Add-Type @"
using System;
using System.Text;
using System.Collections.Generic;
using System.Runtime.InteropServices;
public static class WorkspaceWin {
  [StructLayout(LayoutKind.Sequential)] public struct R { public int Left, Top, Right, Bottom; }
  public delegate bool EnumProc(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int mode);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h,int x,int y,int w,int t,bool paint);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool EnumChildWindows(IntPtr h, EnumProc cb, IntPtr l);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr hdc, uint flags);
  public static List<string> ChildClasses(IntPtr root) {
    var list = new List<string>();
    EnumChildWindows(root, (h, l) => { var sb = new StringBuilder(256); GetClassName(h, sb, 256); list.Add(sb.ToString()); return true; }, IntPtr.Zero);
    return list;
  }
}
"@
[void][WorkspaceWin]::SetProcessDPIAware()
$out = Join-Path $PWD 'ui-evidence'
New-Item -ItemType Directory -Force $out | Out-Null
$folder = Join-Path $env:RUNNER_TEMP "ui-run-$Label"
Expand-Archive -LiteralPath $Archive -DestinationPath $folder -Force
$exe = Get-Item -LiteralPath (Join-Path $folder 'multi-agent-account-manager.exe')

# --- Environment probe (takeover D3): a missing Runtime must be
# distinguishable from an application failure.
$wv2 = Get-ItemProperty -LiteralPath 'HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}' -ErrorAction SilentlyContinue
$edge = Get-ItemProperty -LiteralPath 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\msedge.exe' -ErrorAction SilentlyContinue
[pscustomobject]@{
  webview2RuntimeVersion = $wv2.pv
  edgePath = $edge.'(default)'
  os = [Environment]::OSVersion.VersionString
  psVersion = $PSVersionTable.PSVersion.ToString()
  captureMethod = 'native: EnumChildWindows + UI Automation + PrintWindow'
} | ConvertTo-Json | Set-Content (Join-Path $out "$Label-environment.json")
if (-not $wv2.pv) { throw 'WebView2 Runtime not installed on this runner (registry pv missing)' }

function Wait-Window($proc, [int]$seconds) {
  $sw = [Diagnostics.Stopwatch]::StartNew()
  do { Start-Sleep -Milliseconds 80; $proc.Refresh(); if ($proc.HasExited) { throw "Application exited: $($proc.ExitCode)" } }
  until ($proc.MainWindowHandle -ne 0 -or $sw.Elapsed.TotalSeconds -gt $seconds)
  return $sw.ElapsedMilliseconds
}
function Stop-App($proc, [string]$profileMarker) {
  if ($proc -and -not $proc.HasExited) { Stop-Process -InputObject $proc -Force -ErrorAction SilentlyContinue }
  Start-Sleep -Milliseconds 600
  Get-CimInstance Win32_Process -Filter "Name='msedgewebview2.exe'" -ErrorAction SilentlyContinue |
    Where-Object { $_.CommandLine -and $_.CommandLine.Contains($profileMarker) } |
    ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
}
function Get-ChildClasses([IntPtr]$h) { return @([WorkspaceWin]::ChildClasses($h)) }
function Get-UiaNames([IntPtr]$h) {
  $root = [System.Windows.Automation.AutomationElement]::FromHandle($h)
  if (-not $root) { return @() }
  $all = $root.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
  $names = New-Object System.Collections.Generic.List[string]
  foreach ($el in $all) { $n = $el.Current.Name; if ($n -and $n.Trim().Length -gt 0) { $names.Add($n.Trim()) } }
  return @($names)
}
function Find-UiaButton([IntPtr]$h, [string]$name) {
  $root = [System.Windows.Automation.AutomationElement]::FromHandle($h)
  if (-not $root) { return $null }
  $cond = New-Object System.Windows.Automation.AndCondition(
    (New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::NameProperty, $name)),
    (New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::ControlTypeProperty, [System.Windows.Automation.ControlType]::Button)))
  return $root.FindFirst([System.Windows.Automation.TreeScope]::Descendants, $cond)
}
function Invoke-Uia($el) {
  if (-not $el) { return $false }
  $pat = $null
  if ($el.TryGetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern, [ref]$pat)) { $pat.Invoke(); return $true }
  try { $el.SetFocus(); [Windows.Forms.SendKeys]::SendWait('{ENTER}'); return $true } catch { return $false }
}
function Measure-Bitmap($bitmap) {
  $colors = [Collections.Generic.HashSet[int]]::new(); $sum = 0.0; $count = 0
  for ($x = 5; $x -lt $bitmap.Width - 4; $x += 7) { for ($y = 5; $y -lt $bitmap.Height - 4; $y += 7) {
    $px = $bitmap.GetPixel($x, $y); [void]$colors.Add($px.ToArgb())
    $sum += (0.2126 * $px.R + 0.7152 * $px.G + 0.0722 * $px.B); $count++
  } }
  return [pscustomobject]@{ Colors = $colors.Count; MeanLuminance = [Math]::Round($sum / [Math]::Max($count, 1), 2); Method = '' }
}
function Capture-Window([IntPtr]$h, [string]$path) {
  $rect = New-Object WorkspaceWin+R
  if (-not [WorkspaceWin]::GetWindowRect($h, [ref]$rect)) { throw 'No window bounds' }
  $w = $rect.Right - $rect.Left; $ht = $rect.Bottom - $rect.Top
  if ($w -lt 50 -or $ht -lt 50) { throw "Window too small: ${w}x${ht}" }
  $bitmap = New-Object Drawing.Bitmap $w, $ht
  $g = [Drawing.Graphics]::FromImage($bitmap)
  try {
    $hdc = $g.GetHdc()
    try { $printed = [WorkspaceWin]::PrintWindow($h, $hdc, 2) } finally { $g.ReleaseHdc($hdc) }
    $stats = Measure-Bitmap $bitmap
    if (-not $printed -or $stats.Colors -lt 8) {
      [void][WorkspaceWin]::ShowWindow($h, 9); [void][WorkspaceWin]::SetForegroundWindow($h); Start-Sleep -Milliseconds 700
      $g.CopyFromScreen((New-Object Drawing.Point $rect.Left, $rect.Top), [Drawing.Point]::Empty, (New-Object Drawing.Size $w, $ht))
      $stats = Measure-Bitmap $bitmap
      $stats.Method = 'CopyFromScreen-fallback'
    } else { $stats.Method = 'PrintWindow' }
    if ($stats.Colors -lt 8) { throw "Capture failed content check (distinct colours=$($stats.Colors))" }
    $bitmap.Save($path, [Drawing.Imaging.ImageFormat]::Png)
    return $stats
  } finally { $g.Dispose(); $bitmap.Dispose() }
}

# ============ Phase 1: CDP root-cause diagnostic (evidence only) ============
$listener = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback, 0)
$listener.Start(); $port = $listener.LocalEndpoint.Port; $listener.Stop()
$diagProfile = Join-Path $folder 'diag-webview-profile'
$p1 = Start-Process -FilePath $exe.FullName -WorkingDirectory $folder -PassThru -Environment @{
  WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-address=127.0.0.1 --remote-debugging-port=$port"
  WEBVIEW2_USER_DATA_FOLDER = $diagProfile }
try {
  $diagMs = Wait-Window $p1 75
  Start-Sleep -Seconds 3
  $wvProcs = @(Get-CimInstance Win32_Process -Filter "Name='msedgewebview2.exe'" -ErrorAction SilentlyContinue |
    Where-Object { $_.CommandLine -and $_.CommandLine.Contains($diagProfile) })
  $switchNames = @()
  foreach ($wp in $wvProcs) { $switchNames += [regex]::Matches($wp.CommandLine, '--[a-zA-Z0-9\-]+') | ForEach-Object { $_.Value } }
  $hasDebugSwitch = [bool]($switchNames | Where-Object { $_ -eq '--remote-debugging-port' })
  $listening = $false
  $deadline = (Get-Date).AddSeconds(10)
  while ((Get-Date) -lt $deadline -and -not $listening) {
    $client = [Net.Sockets.TcpClient]::new()
    try { $client.Connect([Net.IPAddress]::Loopback, $port); $listening = $true } catch { Start-Sleep -Milliseconds 250 } finally { $client.Dispose() }
  }
  [pscustomobject]@{
    stage = 'A-diagnostic'
    webview2RuntimeVersion = $wv2.pv
    windowHandleSeen = ($p1.MainWindowHandle -ne 0)
    startToWindowMs = $diagMs
    debugPort = $port
    portListening = $listening
    webview2ChildProcesses = $wvProcs.Count
    webview2HasRemoteDebuggingSwitch = $hasDebugSwitch
    webview2SwitchNames = @($switchNames | Sort-Object -Unique)
    conclusion = 'Runtime present + window created + browser command line lacks --remote-debugging-port + port never listens => WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS not applied by the app WebView2 environment (Tauri/WRY passes its own AdditionalBrowserArguments).'
  } | ConvertTo-Json -Depth 4 | Set-Content (Join-Path $out "$Label-cdp-diagnostic.json")
} finally { Stop-App $p1 $diagProfile }

# ============ Phase 2: native verification of the shipped app ============
$profile2 = Join-Path $folder 'native-webview-profile'
$p = Start-Process -FilePath $exe.FullName -WorkingDirectory $folder -PassThru -Environment @{ WEBVIEW2_USER_DATA_FOLDER = $profile2 }
try {
  $ms = Wait-Window $p 75
  $h = $p.MainWindowHandle
  if ($h -eq 0) { throw 'No native application window' }
  # Page-load detection via the accessibility tree (replaces the CDP wait).
  $names = @(); $loaded = $false
  $loadDeadline = (Get-Date).AddSeconds(45)
  while ((Get-Date) -lt $loadDeadline) {
    $names = Get-UiaNames $h
    if ($names -contains '开发工作台' -and $names -contains 'DualAgent') { $loaded = $true; break }
    Start-Sleep -Milliseconds 500
  }
  $classes = Get-ChildClasses $h
  $hasWebView2Child = [bool]($classes | Where-Object { $_ -eq 'Chrome_WidgetWin_0' })
  $names | Set-Content (Join-Path $out "$Label-uia-home.txt")
  [pscustomobject]@{
    windowHandleSeen = $true; startToWindowMs = $ms
    webview2ChildWindowPresent = $hasWebView2Child
    childWindowClasses = @($classes | Sort-Object -Unique)
    uiaTextCount = $names.Count; pageLoadedViaUia = $loaded
  } | ConvertTo-Json -Depth 4 | Set-Content (Join-Path $out "$Label-native.json")
  if (-not $loaded) { throw 'Page content not confirmed via UI Automation (home markers missing)' }
  if (-not $hasWebView2Child) { throw 'WebView2 child window (Chrome_WidgetWin_0) not found under the app window' }

  [void][WorkspaceWin]::ShowWindow($h, 9)
  $screen = [Windows.Forms.Screen]::PrimaryScreen.Bounds
  $sizeStats = @()
  foreach ($size in @(@(1280, 800), @(1050, 740), @(800, 600))) {
    $width = [Math]::Min($size[0], $screen.Width - 16); $height = [Math]::Min($size[1], $screen.Height - 16)
    [void][WorkspaceWin]::MoveWindow($h, 4, 4, $width, $height, $true)
    [void][WorkspaceWin]::SetForegroundWindow($h)
    Start-Sleep -Seconds 2
    $st = Capture-Window $h (Join-Path $out "$Label-$width-$height.png")
    $sizeStats += [pscustomobject]@{ size = "${width}x${height}"; colors = $st.Colors; meanLuminance = $st.MeanLuminance; method = $st.Method }
  }
  $sizeStats | ConvertTo-Json | Set-Content (Join-Path $out "$Label-sizes.json")

  if ($Label -eq 'after') {
    # ---- Route tour: every rail entry must render real content.
    [void][WorkspaceWin]::MoveWindow($h, 4, 4, [Math]::Min(1280, $screen.Width - 16), [Math]::Min(800, $screen.Height - 16), $true)
    [void][WorkspaceWin]::SetForegroundWindow($h); Start-Sleep -Seconds 1
    $routes = @(
      @('home', '首页'), @('messages', '消息'), @('accounts', 'AI 账号'), @('team', '开发团队'),
      @('projects', '项目管理'), @('tasks', '任务中心'), @('codex', 'Codex'), @('builds', '编译中心'),
      @('settings', '设置'), @('bridge', 'Bridge 连接'), @('sync', '加密同步'))
    $tour = @()
    foreach ($r in $routes) {
      $entry = [ordered]@{ route = $r[0]; button = $r[1]; found = $false; invoked = $false; uiaTextCount = 0; error = '' }
      try {
        $btn = Find-UiaButton $h $r[1]
        if ($btn) { $entry.found = $true; $entry.invoked = Invoke-Uia $btn }
        Start-Sleep -Milliseconds 1100
        $rn = Get-UiaNames $h
        $entry.uiaTextCount = $rn.Count
        $rn | Set-Content (Join-Path $out "after-uia-route-$($r[0]).txt")
        if ($rn.Count -gt 0) { $null = Capture-Window $h (Join-Path $out "after-route-$($r[0]).png") }
      } catch { $entry.error = $_.Exception.Message }
      $tour += [pscustomobject]$entry
    }
    $tour | ConvertTo-Json | Set-Content (Join-Path $out 'after-tour.json')

    # ---- Themes: drive the real <select id="ws-theme"> by keyboard.
    $themeResult = [ordered]@{ selectFound = $false; themes = @() }
    try {
      $palette = Find-UiaButton $h '外观'
      if ($palette) { [void](Invoke-Uia $palette) }
      Start-Sleep -Milliseconds 1200
      $root = [System.Windows.Automation.AutomationElement]::FromHandle($h)
      $selCond = New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::AutomationIdProperty, 'ws-theme')
      $sel = $root.FindFirst([System.Windows.Automation.TreeScope]::Descendants, $selCond)
      if (-not $sel) {
        $cbCond = New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::ControlTypeProperty, [System.Windows.Automation.ControlType]::ComboBox)
        $sel = $root.FindFirst([System.Windows.Automation.TreeScope]::Descendants, $cbCond)
      }
      if ($sel) {
        $themeResult.selectFound = $true
        $sel.SetFocus(); Start-Sleep -Milliseconds 400
        for ($i = 0; $i -lt 10; $i++) { [Windows.Forms.SendKeys]::SendWait('{UP}'); Start-Sleep -Milliseconds 120 }
        Start-Sleep -Milliseconds 800
        $themeKeys = @('system', 'light', 'dark', 'oled', 'aurora', 'glacier', 'graphite', 'custom')
        $themeStats = @()
        for ($i = 0; $i -lt $themeKeys.Count; $i++) {
          if ($i -gt 0) { [Windows.Forms.SendKeys]::SendWait('{DOWN}'); Start-Sleep -Milliseconds 900 }
          $st = Capture-Window $h (Join-Path $out "after-theme-$($themeKeys[$i]).png")
          $themeStats += [pscustomobject]@{ theme = $themeKeys[$i]; colors = $st.Colors; meanLuminance = $st.MeanLuminance; method = $st.Method }
        }
        $themeResult.themes = $themeStats
      }
    } catch { $themeResult.error = $_.Exception.Message }
    $themeResult | ConvertTo-Json -Depth 5 | Set-Content (Join-Path $out 'after-themes.json')
  }

  [pscustomobject]@{ label = $Label; metric = 'process start to first nonzero main window handle (not interactive)'; ms = $ms; archiveSHA256 = (Get-FileHash -LiteralPath $Archive).Hash; screen = $screen.ToString(); captureMethod = 'native-uia-printwindow' } |
    ConvertTo-Json | Set-Content (Join-Path $out "$Label.json")
} finally { Stop-App $p $profile2 }
