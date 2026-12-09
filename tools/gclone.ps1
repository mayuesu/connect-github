<#
  gclone —— 带通道回退的 git clone
  用法：
    tools\gclone.cmd https://github.com/torvalds/linux
    tools\gclone.cmd torvalds/linux  D:\code\linux
    tools\gclone.cmd owner/repo -Full          # 完整历史（不加则 --depth 1 浅克隆）
    tools\gclone.cmd owner/repo -Depth 50
#>
[CmdletBinding()]
param(
    [Parameter(Position = 0)][string]$Repo,
    [Parameter(Position = 1)][string]$Dir,
    [int]$Depth = 1,
    [switch]$Full
)

$ErrorActionPreference = 'Stop'
try { [Console]::OutputEncoding = [Text.Encoding]::UTF8 } catch {}
$ProgressPreference = 'SilentlyContinue'
try { [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12 } catch {}
$env:GIT_TERMINAL_PROMPT = '0'

function Fail($msg) {
    Write-Host ''
    Write-Host ('  ' + $msg) -ForegroundColor Red
    Write-Host ''
    exit 1
}

if (-not $Repo) {
    Write-Host ''
    Write-Host '  gclone —— 通过中转通道克隆 GitHub 仓库' -ForegroundColor Cyan
    Write-Host '  用法: gclone.cmd <仓库地址|owner/repo> [目标目录] [-Depth N] [-Full]' -ForegroundColor Gray
    Write-Host '  例:   gclone.cmd https://github.com/torvalds/linux' -ForegroundColor Gray
    Write-Host ''
    exit 0
}

# ---- 解析 owner/repo ----
$spec = $Repo.Trim()
$spec = $spec -replace '^git@github\.com:', ''
$spec = $spec -replace '^https?://(www\.)?github\.com/', ''
$spec = $spec -replace '\.git$', ''
$spec = $spec.Trim('/')
$parts = $spec -split '/'
if ($parts.Count -lt 2) { Fail "看不懂这个仓库地址：$Repo（应形如 owner/repo 或完整 GitHub 链接）" }
$owner = $parts[0]
$name  = $parts[1]

if (-not (Get-Command git -ErrorAction SilentlyContinue)) { Fail '本机没有 git，请先安装 Git for Windows。' }

$target = if ($Dir) { $Dir } else { $name }
$target = [IO.Path]::GetFullPath($target, (Get-Location).Path)

if (Test-Path -LiteralPath $target) {
    if (Get-ChildItem -LiteralPath $target -Force -ErrorAction SilentlyContinue) {
        Fail "目标目录已存在且不为空：$target"
    }
}

$channels = @(
    @{ n = 'gh-proxy.com'; u = "https://gh-proxy.com/https://github.com/$owner/$name.git" },
    @{ n = 'gh-proxy.org'; u = "https://gh-proxy.org/https://github.com/$owner/$name.git" },
    @{ n = '直连';         u = "https://github.com/$owner/$name.git" }
)

$extra = @()
if (-not $Full -and $Depth -gt 0) { $extra += @('--depth', "$Depth") }

Write-Host ''
Write-Host ("  克隆 $owner/$name  ->  $target") -ForegroundColor Cyan
Write-Host ''

$done = $false
foreach ($c in $channels) {
    Write-Host ('  [' + $c.n + '] 尝试…') -NoNewline
    $sw = [Diagnostics.Stopwatch]::StartNew()
    $output = & git clone --quiet @extra $c.u $target 2>&1
    $code = $LASTEXITCODE
    $sw.Stop()

    if ($code -eq 0) {
        Write-Host (' 成功  ' + [int]$sw.Elapsed.TotalSeconds + ' 秒') -ForegroundColor Green
        $done = $true
        break
    }

    Write-Host (' 失败  ' + [int]$sw.Elapsed.TotalSeconds + ' 秒') -ForegroundColor Red
    if (Test-Path -LiteralPath $target) {
        Remove-Item -LiteralPath $target -Recurse -Force -ErrorAction SilentlyContinue
    }
    $detail = ($output | Out-String).Trim()
    if ($detail) {
        $first = ($detail -split "`n" | Where-Object { $_.Trim() } | Select-Object -First 1)
        Write-Host ('         ' + $first) -ForegroundColor DarkGray
    }
}

Write-Host ''
if ($done) {
    Write-Host '  完成。' -ForegroundColor Green
    exit 0
} else {
    Write-Host '  所有通道都没通。先跑 tools\health-check.cmd 看看当前哪个节点还活着。' -ForegroundColor Yellow
    exit 1
}
