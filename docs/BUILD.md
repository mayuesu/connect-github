# 编译说明

## 环境

- Rust stable（本机验证版本：1.100.1）
- 目标：`x86_64-pc-windows-gnu`
- 需要 MinGW-w64（跟随 rustup 的 gnu 工具链即可）

## 直接构建

```powershell
cargo build --release
```

如果遇到下面两个报错，按对应方法处理。

## 坑一：`0xc0000139` STATUS_ENTRYPOINT_NOT_FOUND

编译能过，一运行就报缺少入口点。原因是 GNU 目标下的动态依赖没被正确解析。

```powershell
$env:RUSTFLAGS = '-C linker=rust-lld -C link-self-contained=yes'
cargo build --release
```

## 坑二：`dlltool` 找不到 / 找到错误的 dlltool

PATH 里同时存在多套 MinGW 时会选错。只保留 rustup 工具链自带的那套：

```powershell
$mingw = "$env:RUSTUP_HOME\toolchains\stable-x86_64-pc-windows-gnu\lib\rustlib\x86_64-pc-windows-gnu\bin"
$clean = ($env:PATH -split ';') | Where-Object { $_ -and ($_ -notmatch '(?i)mingw') }
$env:PATH = $mingw + ';' + ($clean -join ';')
```

## 关于 `profile.release.build-override`

`Cargo.toml` 里这段不要删：

```toml
[profile.release.build-override]
opt-level = 0
codegen-units = 16
debug = false
```

`opt-level = "z"` 会传染给依赖的 build script，在 GNU 目标下生成运行时加载失败的可执行文件。这段把它按默认优化编译。

同理 `lto` 和 `panic = "abort"` 在这个工程上会重新触发 `0xc0000139`，已经去掉了。

## 运行形态

构建产物是**控制台子系统**程序：

- 不带参数 → 打开窗口（启动时主动 `FreeConsole`，不占调用方的 cmd 窗口）
- 带命令 → 纯命令行，输出可被管道捕获

## 截图调试

程序内置自截图能力，不需要外部截屏工具：

```powershell
.\connect-github.exe --shot out.bmp --shot-delay 4
.\connect-github.exe --shot out.bmp --shot-delay 4 --shot-bottom   # 滚到底再拍
```

输出是 BMP，可以用 System.Drawing 转 PNG。
