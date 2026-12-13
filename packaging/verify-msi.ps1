# 验证 MSI 真的能装、能跑、能卸。
#
# 打包脚本出错时，MSI 有时还能生成但装不上。这个脚本在 CI 里装一次、跑一次、
# 卸一次，装不上或者程序起不来就直接让这一步失败。
#
# 用法：verify-msi.ps1 [msi路径]
# 不给路径时，默认找临时目录下的 wink.msi（CI 里是 $env:RUNNER_TEMP）。

param(
  [string]$MsiPath = ''
)

$ErrorActionPreference = 'Stop'

# CI 上是 RUNNER_TEMP，本地是 TEMP。
$temp = if ($env:RUNNER_TEMP) { $env:RUNNER_TEMP } else { $env:TEMP }
if (-not $MsiPath) { $MsiPath = Join-Path $temp 'wink.msi' }

if (-not (Test-Path $MsiPath)) { throw "找不到 MSI：$MsiPath" }
Write-Output "验证：$MsiPath"

Write-Output '安装...'
$p = Start-Process msiexec -ArgumentList '/i', $MsiPath, '/qn' -Wait -PassThru
if ($p.ExitCode -ne 0) { throw "install failed: $($p.ExitCode)" }

$exe = Join-Path $env:LOCALAPPDATA 'Programs\wink\wink.exe'
if (-not (Test-Path $exe)) { throw 'wink.exe not found after install' }
Write-Output "已装到：$exe"

# wink 是 GUI 程序，--version 的输出没有控制台可写，所以用 --shot 验证：
# 它会真的把每个界面画一遍并写出 PNG，跑通说明程序真的能工作。
Write-Output '运行（渲染所有界面）...'
$shots = Join-Path $temp 'wink-shots-check'
if (Test-Path $shots) { Remove-Item -Recurse -Force $shots }
$proc = Start-Process -FilePath $exe -ArgumentList '--shot', $shots -Wait -PassThru
if ($proc.ExitCode -ne 0) { throw "render failed: $($proc.ExitCode)" }
$pngs = @(Get-ChildItem $shots -Filter *.png)
Write-Output "已安装并运行，渲染出 $($pngs.Count) 张界面图"
if ($pngs.Count -lt 5) { throw 'too few screenshots' }

Write-Output '卸载...'
$p = Start-Process msiexec -ArgumentList '/x', $MsiPath, '/qn' -Wait -PassThru
if ($p.ExitCode -ne 0) { throw "uninstall failed: $($p.ExitCode)" }

# 卸载后文件与快捷方式都该没了。
if (Test-Path (Join-Path $env:LOCALAPPDATA 'Programs\wink')) {
  throw 'uninstall left files behind'
}
Write-Output '卸载正常，文件清理干净'
