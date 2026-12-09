# connect-github

> 不用梯子、不用 VPN，也能搜 GitHub 项目、读 README、翻源码，还能把本地项目推上去。

Windows 单文件工具，Rust + egui 写的小窗口。双击即用：不装驱动、不改 hosts、不动系统代理，删掉文件夹就等于卸载干净。

![首页](docs/screenshots/shot-home.png)

## 它解决什么问题

某些网络环境下，`github.com` 的 DNS 被污染到假 IP，TLS 握手被切断。表现是：浏览器转圈、`git clone` 卡死、`curl` 超时。装代理软件要买服务、要配置、还有合规风险。

这个工具绕开了"整站访问"的思路，只做真正需要的那几件事：

- **读**：走第三方中转节点（gh-proxy / jsDelivr / GitCode 镜像）取 GitHub 的 API 和原始文件。节点只搬内容，不需要登录态。
- **写**：走 **SSH over 443 + GitHub 真实 IP**。SSH 不经过 TLS，SNI 阻断对它无效，所以推代码这条链路是通的。

代价写清楚：**浏览器里的完整交互做不了**——登录、提 Issue / PR、看 Actions 日志、参与讨论，这些都必须有完整网页会话，中转节点搬不了。

## 功能

### 搜关键词找项目

输入中英文都行，走 GitHub 官方搜索接口拿真实结果，显示星数、语言、更新时间，支持最佳匹配 / 最多星 / 最近更新排序和翻页。

![搜索](docs/screenshots/shot-search.png)

### 读 README、翻源码

点进项目能看星数、Fork、Issue、许可证、体积、更新时间，以及完整 README（markdown 清洗过，中文正常显示）。切到源码页可以列目录、进子目录、点开文件看内容。

![项目详情](docs/screenshots/shot-repo.png)

![源码文件](docs/screenshots/shot-files.png)

### 上传自己的项目

选本地文件夹 + 目标仓库，一键 `git add / commit / push`。走 SSH，不用梯子也能推。

![上传](docs/screenshots/shot-upload.png)

### 通道体检 + 链接转换

启动自动探测 5 条通道的可用性（绿灯可用、红灯挂了、带毫秒耗时）。粘贴任意 GitHub 链接，自动列出镜像网页、下载直链、`git clone` 命令。

## 快速开始

编译好的程序就在仓库里：[`bin/connect-github.exe`](bin/connect-github.exe)（13 MB）。下载下来双击即可，不用安装。

1. 双击 exe，首页顶部输入关键词，回车。
2. 要看项目点「查看」，要翻代码切到「源码文件」。
3. 要上传代码，点「↑ 上传本地项目到 GitHub」，按页面提示把公钥加到 GitHub（只做一次）。

它是单文件程序，不依赖 .NET / Java / Python / VC++ 运行库。中文界面用系统自带黑体；如果系统里没有（比如英文版 Windows），把一个 `simhei.ttf` 放进 exe 同目录的 `fonts\` 文件夹即可。

**系统要求**：Windows 10 / 11 64 位。界面走 DirectX 12，近十年的显卡都支持。

## 命令行接口

同一个 exe，不带参数是窗口，带命令就是 CLI，可以塞进脚本或 CI：

```powershell
.\connect-github.exe search "视频剪辑" --limit 5
.\connect-github.exe repo mli/autocut
.\connect-github.exe readme mli/autocut --plain > readme.txt
.\connect-github.exe ls mli/autocut src
.\connect-github.exe cat mli/autocut setup.py > setup.py
.\connect-github.exe links https://github.com/torvalds/linux
.\connect-github.exe probe
.\connect-github.exe ssh
.\connect-github.exe push D:\myproj your-name/your-repo main
```

所有命令支持 `--json`，stdout 只输出 `{"ok":true,"data":{...}}`。退出码固定：`0` 成功 / `1` 参数错误 / `2` 运行失败 / `3` 未找到。

完整语法、JSON 字段、PowerShell / Python / jq 示例见 [CLI.md](CLI.md)。

## 上传是怎么通的

HTTPS 推送在这类网络下必死：中转节点只放行 GET，`POST` 一律 403，而 `git push` 是 POST。

SSH 是另一条路。GitHub 的 SSH 端口 443 用真实 IP（`140.82.11x.35`）可以直连，因为：

- SSH 不走 TLS，SNI 阻断对它无效
- 用真实 IP + `HostKeyAlias` 就绕过了被污染的 DNS

工具做了这些事：并发探测候选 IP 选最先进的、用 `ssh-keygen` 生成专用密钥、用独立的 `known_hosts`（不碰你原来的）、按 GitHub 的错误文本给出中文提示。

**三个前提，缺一样都推不上去**：

1. 目标仓库**已经在 GitHub 上存在**。建库要调 POST 写接口，中转节点不放行——所以软件不能建库，得先手动建个空仓库。
2. 本机装了 **git**（Git for Windows）。
3. 公钥**已加到 GitHub**（Settings → SSH and GPG keys → New SSH key）。

## 局限（必读）

| 做不到 | 原因 |
|---|---|
| 登录 GitHub、提 Issue / PR、看 Actions | 需要完整网页会话，中转节点搬不了 |
| 创建新仓库 | 建库接口是 POST，中转节点返回 403 |
| 读图片、压缩包等二进制文件 | 只读文本，单文件 400 KB 以内 |
| Windows 7 / 8 | 缺 API Set，且 DX12 后端起不来 |

还有两条日常会撞到的：

- **限流**：GitHub 匿名接口每小时 60 次、搜索每分钟 10 次。超了报 HTTP 403，等一分钟。
- **节点会过期**：第三方中转站是别人的服务，随时可能挂。点「重新检测」，红灯的换掉。

## 项目结构

```
.
├── src/
│   ├── main.rs        入口：CLI / GUI 分发、窗口、图标
│   ├── cli.rs         命令行接口（10 个命令 + JSON 信封）
│   ├── ui.rs          界面（首页 / 搜索 / 项目 / 上传四视图）
│   ├── gh.rs          GitHub API：搜索、详情、README、目录、文件
│   ├── ssh.rs         SSH 通道：IP 探测、密钥生成、认证测试
│   ├── upload.rs      上传流程：init / add / commit / push + 错误翻译
│   ├── links.rs       链接解析与通道地址生成（纯逻辑）
│   └── channels.rs    通道探测
├── docs/screenshots/  界面截图
├── tools/             早期 PowerShell 脚本（clone / 下载 / 通道体检 / SSH 配置）
├── assets/            通道清单
├── panel.html         早期网页版面板（保留可用）
├── CLI.md             命令行文档
└── Cargo.toml
```

代码约 4300 行 Rust。

## 技术栈

| 用途 | 选型 | 备注 |
|---|---|---|
| GUI | eframe / egui 0.28 | 渲染必须用 wgpu（DX12）——在某些机器上 glow/OpenGL 窗口能创建但客户区全白 |
| HTTP | ureq | 同步、零异步运行时，体积小 |
| JSON | serde_json | 只用 `Value`，没引入 derive |
| 上传 | 本机 git + OpenSSH | 不自己实现 git 协议 |
| 深色标题栏 | `DwmSetWindowAttribute` | 没有导入库，用 `LoadLibraryA` + `GetProcAddress` 动态取 |

## 自己编译

需要 Rust（stable）和 MinGW 工具链。Windows GNU 目标下有个坑要避开：

```powershell
# 1. 只保留目标工具链的 mingw，避免多个 mingw 混在 PATH 里
$mingw = "<rustup>\toolchains\stable-x86_64-pc-windows-gnu\lib\rustlib\x86_64-pc-windows-gnu\bin"
$env:PATH = "$mingw;" + (($env:PATH -split ';' | Where-Object { $_ -notmatch '(?i)mingw' }) -join ';')

# 2. 自包含链接，否则运行时报 0xc0000139 (STATUS_ENTRYPOINT_NOT_FOUND)
$env:RUSTFLAGS = '-C linker=rust-lld -C link-self-contained=yes'

cargo build --release
```

`Cargo.toml` 里 `profile.release.build-override` 那段不能删——不然 `opt-level = "z"` 会传染给 build script，重新触发 0xc0000139。

## 作者与许可

作者：**白乌龟**　联系：`3147184593@qq.com`

MIT License，见 [LICENSE](LICENSE)。

**本项目完全公开，禁止任何形式的二次收费或倒卖。** 想用直接用、想改随便改，但别包装一下挂出去卖钱。

如果这个工具帮到你了，点个 Star 就够了。
