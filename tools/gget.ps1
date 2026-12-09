<#
  gget —— 带通道回退的 GitHub 文件下载
  用法：
    tools\gget.cmd https://github.com/owner/repo/releases/download/v1.0/app.zip
    tools\gget.cmd https://github.com/owner/repo/blob/main/README.md
    tools\gget.cmd https://github.com/owner/repo/archive/refs/heads/main.zip -Out D:\down
#>
[CmdletBinding()]
param(
    [Parameter(Position = 0)][string]$Url,
    [Parameter(Position = 1)][string]$Out
)

$ErrorActionPreference = 'Stop'
try { [Console]::OutputEncoding = [Text.Encoding]::UTF8 } catch {}
$ProgressPreference = 'SilentlyContinue'
try { [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12 } catch {}

function Fail($msg) {
    Write-Host ''
    Write-Host ('  ' + $msg) -ForegroundColor Red
    Write-Host ''
    exit 1
}

if (-not $Url) {
    Write-Host ''
    Write-Host '  gget —— 通过中转通道下载 GitHub 文件 / Release / 源码包' -ForegroundColor Cyan
    Write-Host '  用法: gget.cmd <GitHub 链接> [-Out 保存目录]' -ForegroundColor Gray
    Write-Host '  例:   gget.cmd https://github.com/owner/repo/archive/refs/heads/main.zip' -ForegroundColor Gray
    Write-Host ''
    exit 0
}

# ---- 规范化目标地址 ----
$target = $Url.Trim()
$fileKind = $false
$owner = $null; $name = $null; $ref = $null; $path = $null

$m = [regex]::Match($target, '^https?://(?:www\.)?github\.com/([^/]+)/([^/]+)/blob/([^/]+)/(.+)$')
if ($m.Success) {
    $owner = $m.Groups[1].Value; $name = $m.Groups[2].Value
    $ref = $m.Groups[3].Value;    $path = $m.Groups[4].Value
    $target = "https://raw.githubusercontent.com/$owner/$name/$ref/$path"
    $fileKind = $true
}

$m2 = [regex]::Match($target, '^https?://raw\.githubusercontent\.com/([^/]+)/([^/]+)/([^/]+)/(.+)$')
if ($m2.Success) {
    $owner = $m2.Groups[1].Value; $name = $m2.Groups[2].Value
    $ref = $m2.Groups[3].Value;   $path = $m2.Groups[4].Value
    $fileKind = $true
}

# ---- 目标文件名 ----
$leaf = ($target -split '\?')[0].TrimEnd('/').Split('/')[-1]
try { $leaf = [Uri]::UnescapeDataString($leaf) } catch {}
if (-not $leaf) { $leaf = 'download.bin' }
$leaf = $leaf -replace '[\\/:*?"<>|]', '_'

$dir = if ($Out) { $Out } else { (Get-Location).Path }
if (-not (Test-Path -LiteralPath $dir)) { New-Item -ItemType Directory -Path $dir -Force | Out-Null }

$dest = Join-Path $dir $leaf
if (Test-Path -LiteralPath $dest) {
    $base = [IO.Path]::GetFileNameWithoutExtension($leaf)
    $ext  = [IO.Path]::GetExtension($leaf)
    $i = 1
    while (Test-Path -LiteralPath $dest) {
        $dest = Join-Path $dir ("$base ($i)$ext")
        $i++
    }
}

# ---- 候选通道 ----
$cands = @(
    @{ n = 'gh-proxy.com'; u = "https://gh-proxy.com/$target" },
    @{ n = 'gh-proxy.org'; u = "https://gh-proxy.org/$target" }
)
if ($fileKind -and $owner) {
    $p2 = $name.Substring(0, [Math]::Min(2, $name.Length)).ToLower()
    $cands += @{ n = 'jsdelivr';       u = "https://fastly.jsdelivr.net/gh/$owner/$name@$ref/$path" }
    $cands += @{ n = 'raw.gitcode.com'; u = "https://raw.gitcode.com/gh_mirrors/$p2/$name/raw/$ref/$path" }
}
$cands += @{ n = '直连'; u = $target }

Write-Host ''
Write-Host ("  下载 " + $leaf) -ForegroundColor Cyan
Write-Host ''

$done = $false
foreach ($c in $cands) {
    Write-Host ('  [' + $c.n + '] 尝试…') -NoNewline
    $sw = [Diagnostics.Stopwatch]::StartNew()
    $tmp = "$dest.part"
    try {
        Invoke-WebRequest -Uri $c.u -OutFile $tmp -UseBasicParsing -TimeoutSec 120
        $sw.Stop()
        $size = (Get-Item -LiteralPath $tmp).Length
        if ($size -le 0) { throw '文件为空' }
        Move-Item -LiteralPath $tmp -Destination $dest -Force
        if ($size -lt 1024) { $sizeText = "$size B" }
        elseif ($size -lt 1048576) { $sizeText = ([math]::Round($size / 1KB, 1)).ToString() + ' KB' }
        else { $sizeText = ([math]::Round($size / 1MB, 2)).ToString() + ' MB' }
        Write-Host (' 成功  ' + $sizeText + '  ' + [math]::Round($sw.Elapsed.TotalSeconds, 1) + ' 秒') -ForegroundColor Green
        $done = $true
        break
    }
    catch {
        $sw.Stop()
        Write-Host (' 失败  ' + $_.Exception.Message) -ForegroundColor Red
        if (Test-Path -LiteralPath $tmp) { Remove-Item -LiteralPath $tmp -Force -ErrorAction SilentlyContinue }
    }
}

Write-Host ''
if ($done) {
    Write-Host ('  已保存：' + $dest) -ForegroundColor Green
    exit 0
} else {
    Write-Host '  所有通道都没下下来。先跑 tools\health-check.cmd 看节点状态。' -ForegroundColor Yellow
    exit 1
}
