# connect-github 命令行接口

同一个 `connect-github.exe` 有两种形态：

- **不带参数**（或 `--gui`）→ 打开桌面窗口
- **带命令**（`search` / `repo` / `push` …）→ 纯命令行，可被脚本调用

CLI 是为"批量化"准备的：一次搜几十个关键词、把 README 批量存档、在 CI 里检查通道是否还活着、脚本里自动推代码。

当前版本 **1.4.0**，下面每段输出都是本机实测抓的，不是编的。

---

## 一、快速开始

exe 在 `D:\connect-github\`，先进去（或者把这个目录加到 PATH）：

```powershell
cd D:\connect-github

# 搜项目，只看 3 条
.\connect-github.exe search "视频剪辑" --limit 3

# 看项目详情
.\connect-github.exe repo mli/autocut

# 搜完拿 JSON，交给别的工具
.\connect-github.exe search ffmpeg --json | ConvertFrom-Json
```

想把 `connect-github` 当全局命令用，把 exe 目录加进 PATH：

```powershell
# 当前用户永久生效（重开终端后可用）
[Environment]::SetEnvironmentVariable(
  "Path",
  [Environment]::GetEnvironmentVariable("Path","User") + ";D:\connect-github",
  "User")
```

---

## 二、通用规则

**命令格式**

```
connect-github <命令> [位置参数...] [--选项 值] [--开关]
```

选项可以写成 `--sort stars` 或 `--sort=stars`，两种都认。

**输出分流**

- 正常数据 → **stdout**
- 错误信息 → **stderr**

所以 `connect-github cat owner/repo a.txt > a.txt` 不会被错误信息污染。

**`--json` 统一信封**

所有命令加 `--json` 后，stdout 只输出一行 JSON，结构固定：

```json
{"ok": true,  "data": { ... }}
{"ok": false, "error": "错误原因"}
```

`data` 的内部结构见每个命令的说明。

**退出码**

| 码 | 含义 |
|---|---|
| 0 | 成功 |
| 1 | 参数错误（命令写错、缺参数） |
| 2 | 运行失败（网络、限流、推送失败、认证失败） |
| 3 | 未找到（仓库不存在、链接解析不出、文件不是文本） |

判断成败只用退出码，比解析文案可靠。`$LASTEXITCODE`（PowerShell）/ `%ERRORLEVEL%`（cmd）都能直接读。

**编码**

程序启动时把控制台输出码页设成 UTF-8（65001）。如果中文乱码：

- cmd：先 `chcp 65001`
- PowerShell 5.1：先 `chcp 65001`，或直接用 PowerShell 7

**旧写法仍然能用**

| 旧写法 | 等价新写法 |
|---|---|
| `--search 关键词` | `search 关键词` |
| `--probe` | `probe` |
| `--ssh-test` | `ssh` |
| `--push 目录 owner/repo 分支` | `push 目录 owner/repo 分支` |
| `--selftest` | `selftest` |
| `--help` / `-h` | `help` |
| `--version` / `-V` | `version` |

---

## 三、命令参考

### search —— 搜索仓库

```
connect-github search <关键词> [--sort best|stars|updated] [--page N] [--limit N] [--json]
```

| 选项 | 说明 |
|---|---|
| `--sort` | `best` 最佳匹配（默认）、`stars` 最多星、`updated` 最近更新 |
| `--page` | 页码，从 1 开始，每页 20 条 |
| `--limit` | 本地截断条数，默认 20 |

```powershell
PS> .\connect-github.exe search "视频剪辑" --limit 2
「视频剪辑」共 1,817 个仓库，第 1/91 页

1. mli/autocut
   ★ 7,880   Python   更新 2026-11-23
   用文本编辑器剪视频
   https://github.com/mli/autocut

2. linyqh/NarratoAI
   ★ 12,056   Python   更新 2026-10-24
   利用 AI 大模型，一键解说并剪辑视频
   https://github.com/linyqh/NarratoAI
```

JSON：

```json
{"ok":true,"data":{
  "query":"ffmpeg","sort":"best","page":1,"total":71691,"count":2,
  "items":[
    {"full_name":"FFmpeg/FFmpeg","description":"Mirror of ...","stars":69132,
     "forks":14921,"language":"C","updated":"2026-12-09",
     "url":"https://github.com/FFmpeg/FFmpeg","archived":false,
     "topics":["audio","c","ffmpeg"]}
  ]}}
```

字段说明：`count` 是本次返回条数，`total` 是 GitHub 上的总数；`updated` 已截成 `YYYY-MM-DD`。

---

### repo —— 仓库详情

```
connect-github repo <owner/repo> [--json]
```

```powershell
PS> .\connect-github.exe repo mli/autocut
mli/autocut
用文本编辑器剪视频
★ 7,880   Fork 835   Issue 21
语言 Python   许可证 Apache-2.0   体积 847.0 KB   默认分支 main   更新 2026-11-23
网页 https://github.com/mli/autocut
镜像 https://gitcode.com/gh_mirrors/au/autocut
下载 https://gh-proxy.com/https://github.com/mli/autocut/archive/refs/heads/main.zip
```

JSON 的 `data` 字段：`full_name` `description` `stars` `forks` `open_issues` `language` `license` `pushed_at` `default_branch` `size_kb` `archived` `homepage` `topics` `html_url` `mirror_url` `zip_url`。

`zip_url` 是能直接下载的源码包地址（走了可用通道），`mirror_url` 是能在浏览器打开的镜像页。

---

### readme —— 输出 README

```
connect-github readme <owner/repo> [--plain] [--json]
```

默认输出 GitHub 上的 markdown 原文；`--plain` 去掉标记变成纯文本（`#`、`**`、``` 这些会被清掉）。

```powershell
PS> .\connect-github.exe readme mli/autocut --plain | Select-Object -First 3
AutoCut: 通过字幕来剪切视频

AutoCut 对你的视频自动生成字幕。然后你选择需要保留的句子，AutoCut 将对你视频中对应的片段裁切并保存。
```

存档到本地：

```powershell
.\connect-github.exe readme mli/autocut --plain > autocut-readme.txt
```

JSON：`{"repo":"mli/autocut","chars":8712,"plain":true,"readme":"..."}`

---

### ls —— 列目录

```
connect-github ls <owner/repo> [路径] [--branch B] [--json]
```

不写路径就是仓库根目录；不写 `--branch` 会自动取默认分支。

```powershell
PS> .\connect-github.exe ls mli/autocut
/  (分支 main)
  .github/
  autocut/
  imgs/
  test/
  .gitignore                                   1.8 KB
  Dockerfile                                   281 B
  Dockerfile.cuda                              199 B
  LICENSE                                      11.1 KB
  README.md                                    11.1 KB
  setup.cfg                                    397 B
  setup.py                                     888 B
  tea.yaml                                     126 B
```

子目录：`.\connect-github.exe ls mli/autocut autocut`

JSON：`data.entries` 是数组，每项 `{"name","path","type":"dir|file","size"}`，目录的 `size` 为 0。

---

### cat —— 输出文件内容

```
connect-github cat <owner/repo> <文件路径> [--branch B] [--json]
```

内容原样写到 stdout，可以直接重定向：

```powershell
PS> .\connect-github.exe cat mli/autocut README.md | Select-Object -First 3
# AutoCut: 通过字幕来剪切视频

AutoCut 对你的视频自动生成字幕。然后你选择需要保留的句子，AutoCut 将对你视频中对应的片段裁切并保存。
```

整份保存：

```powershell
.\connect-github.exe cat mli/autocut setup.py > setup.py
```

JSON：`{"repo","path","branch","lines","chars","binary","content"}`。

限制：单文件 400 KB 以内，且得是文本。超了或二进制会返回退出码 3。

---

### links —— 链接转通道

```
connect-github links <GitHub链接 | owner/repo> [--json]
```

支持：仓库主页、`/blob/` 文件页、`/tree/` 目录、`raw.githubusercontent.com`、`/releases/download/`、`/archive/` 源码包、`git@github.com:` 地址、`owner/repo` 简写。

```powershell
PS> .\connect-github.exe links https://github.com/mli/autocut/blob/main/README.md
https://github.com/mli/autocut/blob/main/README.md  ->  mli/autocut  文件

镜像网页
  https://gitcode.com/gh_mirrors/au/autocut/blob/main/README.md
  GitCode 镜像，能看代码和 README（热门仓库才有）

主通道
  https://gh-proxy.com/https://raw.githubusercontent.com/mli/autocut/main/README.md
  下载这个文件
...
```

JSON：`data.links` 数组，每项 `{"tag","kind":"web|download|command","value","note"}`。`value` 就是可直接用的 URL 或命令。

只想要下载直链：

```powershell
$j = .\connect-github.exe links mli/autocut --json | ConvertFrom-Json
$j.data.links | Where-Object kind -eq 'download' | Select-Object -First 1 -ExpandProperty value
```

---

### probe —— 探测通道

```
connect-github probe [--json]
```

```powershell
PS> .\connect-github.exe probe
通道                       状态      耗时
gh-proxy.com               可用      2417 ms
gh-proxy.org               可用      1041 ms
fastly.jsdelivr.net        可用      466 ms
raw.gitcode.com            可用      483 ms
GitCode 镜像站             可用      1233 ms
可用 5 / 5
```

JSON：`{"alive":5,"total":5,"channels":[{"name","ok","ms"}]}`

整条链路都不可用也返回退出码 0 —— 探测本身成功了，结果在数据里。

---

### ssh —— SSH 通道状态

```
connect-github ssh [--json]
```

```powershell
PS> .\connect-github.exe ssh
git       git version 2.56.0.windows.4
公钥文件  C:\Users\你\.ssh\gh_access_key
公钥      ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAA... gh-access@你的电脑名
SSH 入口  140.82.116.35:443
认证      失败 → 能连上 GitHub，但这个密钥还没登记到你的账号（Permission denied）

若提示 Permission denied (publickey)，把上面的公钥加到 GitHub：
  Settings → SSH and GPG keys → New SSH key
```

认证成功退出码 **0**，失败 **2**。首次运行会自动生成密钥（几秒）。

JSON：`data` 里有 `git` `git_found` `key_path` `public_key` `endpoint` `endpoint_host` `endpoint_port` `authenticated` `auth_message`。未认证时顶层 `ok:false` 且带 `error`。

采集公钥给脚本用：

```powershell
$pk = (.\connect-github.exe ssh --json | ConvertFrom-Json).data.public_key
$pk
```

---

### push —— 上传本地目录

```
connect-github push <本地目录> <owner/repo> [分支] [--message 说明] [--json]
```

```powershell
PS> .\connect-github.exe push D:\myproj turtle/test-repo main --message "first commit"
本地还不是 git 仓库，正在初始化…
已临时设置提交身份（可在仓库里改）
正在收集文件…
正在提交：first commit
提交完成：[main (root-commit) 00a54e9] first commit
远端：git@140.82.116.35:turtle/test-repo.git（端口 443）
正在推送到 GitHub…
git@140.82.116.35: Permission denied (publickey).
...
对方的密钥没登记，或这个密钥没有该仓库的写权限。先去 GitHub 添加公钥 / 部署密钥。

失败   1 个文件 / 7 B   分支 main
```

成功时最后一行是 `成功  N 个文件 / X MB   分支 main`，退出码 0。

JSON：`{"ok":true,"data":{"ok":true,"dir","repo","branch","message","files","bytes","endpoint","log":["..."]}}`。失败时顶层 `ok:false`，完整过程在 `data.log`。

前提（三条，缺一样都推不上去）：

1. 目标仓库**已经在 GitHub 上存在**。软件不能建库——建库要 POST 写接口，中转节点一律 403。
2. 本机装了 **git**（`Git for Windows`）。
3. 公钥**已加到 GitHub**（`connect-github ssh` 显示"认证 成功"）。

---

### selftest —— 自检

```
connect-github selftest [--json]
```

跑 8 条链接解析用例 + 探测全部通道。解析有失败就退出码 2。

```powershell
PS> .\connect-github.exe selftest
[OK]   https://github.com/torvalds/linux                              -> torvalds/linux  仓库  生成 4 条通道
[OK]   https://github.com/torvalds/linux/blob/master/README           -> torvalds/linux  文件  生成 7 条通道
...
链接解析 8/8
通道可用 5/5
```

---

### gui / version / help

```
connect-github                     打开窗口
connect-github gui                 打开窗口
connect-github version             版本号
connect-github help                全部命令
connect-github help search         单个命令的详细说明
```

---

## 四、脚本示例

**PowerShell：批量搜关键词，导出 CSV**

```powershell
$keys = @("视频剪辑", "视频下载", "ffmpeg gui", "字幕")
$rows = foreach ($k in $keys) {
    $r = .\connect-github.exe search $k --limit 5 --json | ConvertFrom-Json
    if ($r.ok) {
        $r.data.items | ForEach-Object {
            [pscustomobject]@{
                关键词 = $k
                仓库   = $_.full_name
                星数   = $_.stars
                语言   = $_.language
            }
        }
    }
    Start-Sleep -Seconds 7   # 搜索接口每分钟 10 次，别打满
}
$rows | Export-Csv repos.csv -NoTypeInformation -Encoding UTF8
```

**PowerShell：批量拉 README 存档**

```powershell
$repos = @("mli/autocut", "FFmpeg/FFmpeg")
foreach ($r in $repos) {
    $name = $r -replace '/', '__'
    .\connect-github.exe readme $r --plain > "$name.txt"
    "存好 $r -> $name.txt"
}
```

**PowerShell：上传前先确认认证**

```powershell
$st = .\connect-github.exe ssh --json | ConvertFrom-Json
if (-not $st.data.authenticated) {
    Write-Error "公钥没登记：$($st.data.public_key)"
    exit 1
}
.\connect-github.exe push D:\myproj turtle/test-repo main
```

**cmd / bat**

```bat
@echo off
chcp 65001 >nul
D:\connect-github\connect-github.exe probe
if errorlevel 2 (
  echo 通道探测执行失败
  exit /b 1
)
D:\connect-github\connect-github.exe search rust gui --limit 5
```

**Python**

```python
import json, subprocess

EXE = r"D:\connect-github\connect-github.exe"

def cg(*args):
    p = subprocess.run([EXE, *args], capture_output=True, text=True, encoding="utf-8")
    return p.returncode, (json.loads(p.stdout) if "--json" in args else p.stdout)

code, data = cg("search", "markdown 编辑器", "--limit", "3", "--json")
if code == 0:
    for it in data["data"]["items"]:
        print(it["full_name"], it["stars"])
```

**jq（Git Bash / WSL 装了 jq）**

```bash
./connect-github.exe search ffmpeg --json | jq -r '.data.items[].full_name'
./connect-github.exe repo FFmpeg/FFmpeg --json | jq '.data.stars'
./connect-github.exe probe --json | jq '.data.channels[] | select(.ok==false) | .name'
```

---

## 五、限制

- **限流**：匿名接口每小时 60 次、搜索每分钟 10 次。超了返回退出码 2，错误里写 HTTP 403。批量脚本记得加 `Start-Sleep`。
- **只能读文本**：单文件 400 KB 以内且是文本。图片、压缩包读不了（给退出码 3）。
- **不能建仓库**：`push` 只能推到已存在的仓库。建库要 POST，中转节点拒绝。
- **依赖 git**：`push` 需要本机有 git，其他命令不需要。
- **依赖第三方节点**：搜索、详情、README、目录、文件全走中转节点。节点挂了整条链路都不通，`probe` 会显示红灯。
- **系统**：Windows 10 / 11 64 位。CLI 不需要显卡，但 exe 是同一个文件，GUI 部分要 DX12。
- **输出语言**：固定中文，没有多语言开关。

---

## 六、作者与声明

作者：**白乌龟**　联系：`3147184593@qq.com`

本项目完全公开，**禁止任何形式的二次收费或倒卖**。代码许可 MIT。

同一份说明也在 `README.md` 里；图形界面首页最底部有「关于 connect-github」卡片。
