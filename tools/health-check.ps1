<#
  通道自检：逐个探测 assets\channels.json 里的通道，生成 assets\status.js 供面板读取。
  直接双击 tools\health-check.cmd 即可，无需参数。
#>
[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
try { [Console]::OutputEncoding = [Text.Encoding]::UTF8 } catch {}
$ProgressPreference = 'SilentlyContinue'
try { [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12 } catch {}

$root     = Split-Path -Parent $PSScriptRoot
$chanPath = Join-Path $root 'assets\channels.json'
$outPath  = Join-Path $root 'assets\status.js'

if (-not (Test-Path -LiteralPath $chanPath)) {
    Write-Host "找不到通道配置文件：$chanPath" -ForegroundColor Red
    exit 1
}

$channels = Get-Content -LiteralPath $chanPath -Raw -Encoding UTF8 | ConvertFrom-Json

Write-Host ''
Write-Host '  GitHub 通道自检' -ForegroundColor Cyan
Write-Host ('  ' + ('-' * 58)) -ForegroundColor DarkGray

$results = @()
foreach ($c in $channels) {
    Write-Host ('  ' + $c.name.PadRight(22)) -NoNewline
    $sw = [Diagnostics.Stopwatch]::StartNew()
    $ok = $false
    $ms = 0
    try {
        $r = Invoke-WebRequest -Uri $c.probe -UseBasicParsing -TimeoutSec 10
        $sw.Stop()
        $ms = [int]$sw.ElapsedMilliseconds
        $body = $r.Content
        if ($body -is [byte[]]) { $body = [Text.Encoding]::UTF8.GetString($body) }
        if ($body -like ('*' + $c.expect + '*')) { $ok = $true }
    }
    catch {
        $sw.Stop()
        $ms = [int]$sw.ElapsedMilliseconds
        $ok = $false
    }

    if ($ok) {
        Write-Host ('可用  ' + $ms.ToString().PadLeft(5) + ' ms') -ForegroundColor Green
    } else {
        Write-Host ('不可用' + $ms.ToString().PadLeft(6) + ' ms') -ForegroundColor Red
    }

    $results += [pscustomobject]@{
        id   = $c.id
        name = $c.name
        kind = $c.kind
        desc = $c.desc
        ok   = $ok
        ms   = $ms
    }
}

$payload = [pscustomobject]@{
    checkedAt = (Get-Date).ToString('yyyy-MM-dd HH:mm')
    channels  = $results
}
$json = $payload | ConvertTo-Json -Depth 5 -Compress
$js = 'window.GH_STATUS = ' + $json + ';' + "`r`n"
[IO.File]::WriteAllText($outPath, $js, (New-Object Text.UTF8Encoding($false)))

$good = ($results | Where-Object { $_.ok }).Count
Write-Host ('  ' + ('-' * 58)) -ForegroundColor DarkGray
Write-Host ('  可用 ' + $good + ' / ' + $results.Count + '，结果已写入 assets\status.js') -ForegroundColor Cyan
if ($good -eq 0) {
    Write-Host '  全部失效：说明当前网络对这些中转节点也不通，建议换个时间段或换网络再试。' -ForegroundColor Yellow
}
Write-Host ''
