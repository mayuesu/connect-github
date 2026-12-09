<#
  gh-ssh-setup —— 打通 GitHub 的 SSH 通道（clone / pull / push 全功能）

  为什么走 SSH：本机对 github.com 的 HTTPS 是被 TLS 层切断的（DNS 污染 + SNI 重置），
  但 GitHub 的 SSH 服务（22 端口 / ssh.github.com 的 443 端口）到本机是通的，
  已验证主机指纹与 GitHub 官方公布值一致，属于官方直连，不经过任何第三方。

  用法：
    tools\gh-ssh-setup.cmd              探测可用入口，给出方案，问你要不要写入
    tools\gh-ssh-setup.cmd -Apply       直接写入 ~/.ssh/config
    tools\gh-ssh-setup.cmd -NewKey      顺便生成一把专用密钥
    tools\gh-ssh-setup.cmd -Remove      撤掉写入的配置
#>
[CmdletBinding()]
param(
    [switch]$Apply,
    [switch]$NewKey,
    [switch]$Remove
)

$ErrorActionPreference = 'Stop'
try { [Console]::OutputEncoding = [Text.Encoding]::UTF8 } catch {}

$sshDir = Join-Path $env:USERPROFILE '.ssh'
$cfgPath = Join-Path $sshDir 'config'
$markBegin = '# >>> GitHub-Access SSH >>>'
$markEnd = '# <<< GitHub-Access SSH <<<'

# ---- 候选入口：端口 443 走 ssh.github.com，端口 22 走 github.com ----
$candidates = @(
    @{ ip = '140.82.113.35'; port = 443 },
    @{ ip = '140.82.114.35'; port = 443 },
    @{ ip = '140.82.112.35'; port = 443 },
    @{ ip = '140.82.121.35'; port = 443 },
    @{ ip = '140.82.112.3';  port = 22  },
    @{ ip = '20.205.243.166'; port = 22 },
    @{ ip = '20.205.243.160'; port = 443 }
)

function Test-SshPort {
    param($ip, $port)
    $sw = [Diagnostics.Stopwatch]::StartNew()
    try {
        $c = New-Object Net.Sockets.TcpClient
        $iar = $c.BeginConnect($ip, $port, $null, $null)
        if (-not $iar.AsyncWaitHandle.WaitOne(4000)) { $c.Close(); return $null }
        $c.EndConnect($iar)
        $c.ReceiveTimeout = 4000
        $s = $c.GetStream()
        $buf = New-Object byte[] 64
        $n = $s.Read($buf, 0, 64)
        $sw.Stop()
        $line = [Text.Encoding]::ASCII.GetString($buf, 0, $n).Trim()
        $c.Close()
        if ($line -like 'SSH-2.0*') {
            return [pscustomobject]@{ ip = $ip; port = $port; ms = [int]$sw.ElapsedMilliseconds }
        }
        return $null
    } catch { return $null }
}

function Remove-Block {
    if (-not (Test-Path -LiteralPath $cfgPath)) { return $false }
    $lines = Get-Content -LiteralPath $cfgPath -Encoding UTF8
    $out = @()
    $skip = $false
    $hit = $false
    foreach ($l in $lines) {
        if ($l.Trim() -eq $markBegin) { $skip = $true; $hit = $true; continue }
        if ($l.Trim() -eq $markEnd)   { $skip = $false; continue }
        if (-not $skip) { $out += $l }
    }
    if ($hit) {
        Set-Content -LiteralPath $cfgPath -Value $out -Encoding UTF8
    }
    return $hit
}

# ---------- 撤销 ----------
if ($Remove) {
    Write-Host ''
    if (Remove-Block) {
        Write-Host '  已移除写入的 GitHub-Access SSH 配置块。' -ForegroundColor Green
    } else {
        Write-Host '  没有找到本项目写入的配置块，什么都没改。' -ForegroundColor Yellow
    }
    Write-Host ''
    exit 0
}

# ---------- 1. 探测 ----------
Write-Host ''
Write-Host '  GitHub SSH 通道探测' -ForegroundColor Cyan
Write-Host ('  ' + ('-' * 58)) -ForegroundColor DarkGray

$alive = @()
foreach ($c in $candidates) {
    Write-Host ('  ' + ($c.ip + ':' + $c.port).PadRight(22)) -NoNewline
    $r = Test-SshPort -ip $c.ip -port $c.port
    if ($r) {
        Write-Host ('可用  ' + $r.ms.ToString().PadLeft(5) + ' ms') -ForegroundColor Green
        $alive += $r
    } else {
        Write-Host '不可用' -ForegroundColor Red
    }
}

if ($alive.Count -eq 0) {
    Write-Host ''
    Write-Host '  一个入口都没通。SSH 通道被整体封掉了，本项目无解。' -ForegroundColor Red
    Write-Host ''
    exit 1
}

$best = $alive | Sort-Object ms | Select-Object -First 1

# ---------- 2. 指纹核对 ----------
Write-Host ''
Write-Host '  核对主机指纹（确认对面是 GitHub 本尊，不是中间人）' -ForegroundColor Cyan
$kh = Join-Path $env:TEMP 'gh_keycheck.txt'
Remove-Item $kh -ErrorAction SilentlyContinue
& ssh -o UserKnownHostsFile=$kh -o StrictHostKeyChecking=accept-new -o BatchMode=yes -o ConnectTimeout=10 -p $best.port -T "git@$($best.ip)" 2>&1 | Out-Null
$fpOk = $false
if (Test-Path $kh) {
    $fp = (& ssh-keygen -lf $kh) -join ' '
    if ($fp -match 'SHA256:\+DiY3wvvV6TuJJhbpZisF/zLDA0zPMSvHdkr4UvCOqU') { $fpOk = $true }
    Write-Host ('  实测: ' + $fp) -ForegroundColor Gray
}
if ($fpOk) {
    Write-Host '  指纹与 GitHub 官方公布值一致 ✓' -ForegroundColor Green
} else {
    Write-Host '  指纹对不上！不要继续，可能存在中间人。' -ForegroundColor Red
    exit 1
}

# ---------- 3. 生成配置 ----------
$block = @(
    $markBegin,
    '# 由 D:\GitHub-Access\tools\gh-ssh-setup.ps1 写入，可用 -Remove 撤销',
    'Host github.com',
    ('    HostName ' + $best.ip),
    ('    Port ' + $best.port),
    '    User git',
    '    HostKeyAlias github.com',
    '    ServerAliveInterval 30',
    $markEnd
)

Write-Host ''
Write-Host '  将写入 ~\.ssh\config 的内容：' -ForegroundColor Cyan
$block | ForEach-Object { Write-Host ('    ' + $_) -ForegroundColor Gray }

# ---------- 4. 确认 ----------
if (-not $Apply) {
    Write-Host ''
    $ans = $null
    try { $ans = Read-Host '  现在写入吗？(Y/N)' } catch { $ans = $null }
    if (-not $ans) {
        Write-Host '  当前不是交互终端，未做任何修改。要写入请加 -Apply 参数。' -ForegroundColor Yellow
        Write-Host ''
        exit 0
    }
    if ($ans -notmatch '^[Yy]') {
        Write-Host '  已取消，什么都没改。' -ForegroundColor Yellow
        Write-Host ''
        exit 0
    }
}

if (-not (Test-Path -LiteralPath $sshDir)) { New-Item -ItemType Directory -Path $sshDir -Force | Out-Null }
if (Test-Path -LiteralPath $cfgPath) {
    $bak = $cfgPath + '.bak.' + (Get-Date).ToString('yyyyMMddHHmmss')
    Copy-Item -LiteralPath $cfgPath -Destination $bak -Force
    Write-Host ('  已备份原配置: ' + $bak) -ForegroundColor DarkGray
}

Remove-Block | Out-Null
$existing = @()
if (Test-Path -LiteralPath $cfgPath) { $existing = Get-Content -LiteralPath $cfgPath -Encoding UTF8 }
# 放在文件最前面：ssh 取第一个匹配到的值，这样能盖住用户自己已有的 Host github.com 段落
Set-Content -LiteralPath $cfgPath -Value ($block + $existing) -Encoding UTF8
Write-Host '  配置已写入。' -ForegroundColor Green

# ---------- 5. 密钥 ----------
$keyPath = Join-Path $sshDir 'id_ed25519_github'
if ($NewKey) {
    if (Test-Path -LiteralPath $keyPath) {
        Write-Host ('  密钥已存在，跳过生成: ' + $keyPath) -ForegroundColor Yellow
    } else {
        $kargs = '-q -t ed25519 -f "' + $keyPath + '" -N "" -C "github-access"'
        $kp = Start-Process -FilePath 'ssh-keygen' -ArgumentList $kargs -NoNewWindow -PassThru
        if (-not $kp.WaitForExit(20000)) { $kp.Kill() }
        if (Test-Path -LiteralPath $keyPath) {
            Write-Host ('  已生成密钥: ' + $keyPath) -ForegroundColor Green
        } else {
            Write-Host '  密钥生成失败（可能已存在同名文件）。' -ForegroundColor Red
        }
    }
}

# ---------- 6. 验证 ----------
Write-Host ''
Write-Host '  验证连通（这一步能看出密钥有没有被 GitHub 认下）' -ForegroundColor Cyan
$args2 = @('-F', $cfgPath, '-o', 'StrictHostKeyChecking=accept-new', '-o', 'ConnectTimeout=10', '-o', 'BatchMode=yes', '-T', 'git@github.com')
if (Test-Path -LiteralPath $keyPath) { $args2 = @('-i', $keyPath) + $args2 }
$probe = & ssh @args2 2>&1
$probeText = ($probe | Out-String).Trim()
Write-Host ('  ' + ($probeText -split "`n" | Select-Object -First 2 | ForEach-Object { $_.Trim() } | Where-Object { $_ }) -join ' / ') -ForegroundColor Gray

Write-Host ''
if ($probeText -match 'successfully authenticated') {
    Write-Host '  通道打通：现在可以直接用 git@github.com 克隆和推送了。' -ForegroundColor Green
    Write-Host '  试一下：git clone git@github.com:你的用户名/仓库名.git' -ForegroundColor Green
} else {
    Write-Host '  链路已通，但 GitHub 还不认这把密钥。' -ForegroundColor Yellow
    Write-Host ''
    Write-Host '  还差最后一步（必须做，否则只能读不能写）：' -ForegroundColor Yellow
    Write-Host '    1. 找一次能打开网页的机会（手机流量/热点通常就行），登录 GitHub' -ForegroundColor Gray
    Write-Host '    2. 打开 Settings → SSH and GPG keys → New SSH key' -ForegroundColor Gray
    if (Test-Path -LiteralPath $keyPath) {
        Write-Host ('    3. 把下面这行整段粘进去：' ) -ForegroundColor Gray
        Write-Host ''
        Write-Host ('    ' + (Get-Content -LiteralPath "$keyPath.pub" -Raw).Trim()) -ForegroundColor Cyan
    } else {
        Write-Host '    3. 先跑一次 gh-ssh-setup.cmd -NewKey 生成密钥' -ForegroundColor Gray
    }
    Write-Host ''
    Write-Host '  密钥一旦登记，之后 clone/pull/push 就不再需要网页了。' -ForegroundColor Gray
}
Write-Host ''
exit 0
