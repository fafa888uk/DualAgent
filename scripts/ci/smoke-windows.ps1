# Windows 便携版冒烟测试：在 CI 的 windows 任务构建完成后执行。
# 把便携版 ZIP 解压到临时目录，启动主程序，等待 8 秒后断言进程仍存活
# （未崩溃退出），最后只停止本脚本启动的那一个进程（按进程 Id），
# 不按进程名全局结束，避免误杀 Runner 上的其他进程。
# 局限：GitHub 托管 Runner 无交互式桌面会话，本脚本只能验证程序能启动
# 并保持运行，不能验证 GUI 渲染、IPC 点击与真实账号流程；这些仍需真机
# 验收（见 docs/acceptance.json）。
$ErrorActionPreference = 'Stop'
$root = Resolve-Path (Join-Path $PSScriptRoot '../..')
$output = if ($env:DUALAGENT_ARTIFACT_DIR) { $env:DUALAGENT_ARTIFACT_DIR } else { Join-Path $root 'release-dist' }
$zip = Join-Path $output 'dualagent-windows-x64-portable.zip'
if (-not (Test-Path -LiteralPath $zip -PathType Leaf)) { throw "Portable archive not found: $zip" }

$work = Join-Path ([IO.Path]::GetTempPath()) ("dualagent-smoke-" + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Force -Path $work | Out-Null
$proc = $null
try {
  Expand-Archive -LiteralPath $zip -DestinationPath $work -Force
  $exe = Join-Path $work 'multi-agent-account-manager.exe'
  if (-not (Test-Path -LiteralPath $exe -PathType Leaf)) { throw 'Portable archive is missing the client executable' }

  $proc = Start-Process -FilePath $exe -WorkingDirectory $work -PassThru
  Write-Host "Started portable client, PID $($proc.Id); waiting 8 seconds..."
  Start-Sleep -Seconds 8

  $proc.Refresh()
  if ($proc.HasExited) {
    throw "Client exited during smoke test with code $($proc.ExitCode)"
  }
  Write-Host "Smoke test passed: client still running after 8 seconds (PID $($proc.Id))."
} finally {
  if ($null -ne $proc) {
    # 只停止本脚本启动的进程 Id，先刷新状态避免对已退出进程重复操作。
    $proc.Refresh()
    if (-not $proc.HasExited) {
      Stop-Process -Id $proc.Id -Force
      Write-Host "Stopped smoke-test process $($proc.Id)."
    }
  }
  Remove-Item -LiteralPath $work -Recurse -Force -ErrorAction SilentlyContinue
}
