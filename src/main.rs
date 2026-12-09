//! connect-github —— 不用梯子也能用 GitHub 的 Windows 工具
//!
//! 一个 exe 两种形态：
//! - 不带参数（或 --gui*）→ 桌面窗口
//! - 带命令（search / repo / push ...）→ 命令行接口，可被脚本调用
//!
//! 构建为控制台子系统，保证管道里能拿到完整输出；进 GUI 时主动断开控制台。

mod channels;
mod cli;
mod gh;
mod links;
mod ssh;
mod ui;
mod upload;

#[cfg(windows)]
fn fix_console_utf8() {
    extern "system" {
        fn SetConsoleOutputCP(cp: u32) -> i32;
    }
    unsafe {
        SetConsoleOutputCP(65001);
    }
}

#[cfg(not(windows))]
fn fix_console_utf8() {}

/// 进图形界面前断开控制台：不占着调用方的 cmd 窗口，也不让黑框留在桌面上。
#[cfg(windows)]
fn detach_console() {
    extern "system" {
        fn FreeConsole() -> i32;
    }
    unsafe {
        FreeConsole();
    }
}

#[cfg(not(windows))]
fn detach_console() {}

/// 双击启动时控制台会先闪一下；在渲染前先把它藏掉，闪得更短。
#[cfg(windows)]
fn hide_console_window() {
    extern "system" {
        fn GetConsoleWindow() -> isize;
        fn ShowWindow(h: isize, cmd: i32) -> i32;
    }
    unsafe {
        let h = GetConsoleWindow();
        if h != 0 {
            ShowWindow(h, 0); // SW_HIDE
        }
    }
}

#[cfg(not(windows))]
fn hide_console_window() {}

fn looks_like_gui(raw: &[String]) -> bool {
    match raw.first() {
        None => true,
        Some(a) => a == "gui" || a.starts_with("--gui") || a == "--shot",
    }
}

/// 程序图标：深底 + 绿色圆环（无外部资源依赖）
fn make_icon() -> eframe::egui::IconData {
    let s: u32 = 64;
    let mut rgba = vec![0u8; (s * s * 4) as usize];
    let c = (s as f32 - 1.0) / 2.0;
    for y in 0..s {
        for x in 0..s {
            let i = ((y * s + x) * 4) as usize;
            let dx = x as f32 - c;
            let dy = y as f32 - c;
            let d = (dx * dx + dy * dy).sqrt();
            if d <= 30.0 {
                rgba[i] = 11;
                rgba[i + 1] = 15;
                rgba[i + 2] = 22;
                rgba[i + 3] = 255;
                let ring = d > 15.0 && d < 21.0;
                // 右上角开一个缺口，像字母 G 的开口
                let gap = dx > 6.0 && dy < -6.0;
                if ring && !gap {
                    rgba[i] = 46;
                    rgba[i + 1] = 160;
                    rgba[i + 2] = 67;
                }
            }
        }
    }
    eframe::egui::IconData {
        rgba,
        width: s,
        height: s,
    }
}

fn run_gui(cfg: ui::Config) {
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([1010.0, 820.0])
            .with_min_inner_size([720.0, 560.0])
            .with_title("connect-github")
            .with_icon(make_icon()),
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };

    let _ = eframe::run_native(
        "connect-github",
        options,
        Box::new(move |cc| Ok(Box::new(ui::App::new(cc, cfg)))),
    );
}

fn main() {
    fix_console_utf8();
    let raw: Vec<String> = std::env::args().skip(1).collect();

    // 先判断是不是要开窗口：是的话尽早把控制台藏起来，少闪一下黑框
    if looks_like_gui(&raw) {
        hide_console_window();
    }

    match cli::run(&raw) {
        cli::Outcome::Exit(code) => std::process::exit(code),
        cli::Outcome::Gui(cfg) => {
            detach_console();
            run_gui(cfg);
        }
    }
}
