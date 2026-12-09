//! egui 界面：首页（搜索 + 通道 + 链接转换）/ 搜索结果 / 项目详情

use crate::channels::{self, ProbeResult};
use crate::gh;
use crate::links::{self, Row, RowKind};
use eframe::egui;
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};

const C_BG: egui::Color32 = egui::Color32::from_rgb(11, 15, 22);
const C_CARD: egui::Color32 = egui::Color32::from_rgb(19, 26, 36);
const C_ROW: egui::Color32 = egui::Color32::from_rgb(15, 22, 32);
const C_LINE: egui::Color32 = egui::Color32::from_rgb(31, 43, 58);
const C_TXT: egui::Color32 = egui::Color32::from_rgb(230, 237, 243);
const C_DIM: egui::Color32 = egui::Color32::from_rgb(139, 152, 169);
const C_OK: egui::Color32 = egui::Color32::from_rgb(46, 160, 67);
const C_BAD: egui::Color32 = egui::Color32::from_rgb(248, 81, 73);
const C_ACCENT: egui::Color32 = egui::Color32::from_rgb(56, 139, 253);
const C_STAR: egui::Color32 = egui::Color32::from_rgb(227, 179, 65);

const QUICK: &[(&str, &str)] = &[
    ("torvalds/linux", "Linux 内核"),
    ("microsoft/vscode", "VS Code"),
    ("facebook/react", "React"),
    ("vuejs/vue", "Vue"),
    ("electron/electron", "Electron"),
    ("golang/go", "Go 语言"),
    ("python/cpython", "CPython"),
    ("microsoft/terminal", "Windows Terminal"),
    ("jellyfin/jellyfin", "Jellyfin"),
];

const SUGGEST: &[&str] = &["视频剪辑", "markdown 编辑器", "爬虫", "rust gui", "下载器"];

#[derive(PartialEq, Clone, Copy)]
enum View {
    Home,
    Search,
    Repo,
    Upload,
}

/// 启动时直接进入某个视图（来自命令行参数）
pub enum Init {
    Query(String),
    Repo(String),
    Files(String),
    Upload,
}

/// 启动配置
#[derive(Default)]
pub struct Config {
    pub init: Option<Init>,
    /// (输出 bmp 路径, 启动后多少秒截图)
    pub shot: Option<(String, f64)>,
    /// 截图前先滚到底（用于拍首页底部的「关于」卡片）
    pub shot_bottom: bool,
}

enum Ev {
    Search(Result<gh::Page, String>),
    Detail(Result<gh::Detail, String>),
    Readme(Result<String, String>),
    Tree(Result<Vec<gh::Entry>, String>),
    File(Result<(String, String), String>),
    /// 上传初始化：公钥、可用入口、git 版本
    UpInit(Result<(String, Option<(String, u16)>, Option<String>), String>),
    UpAuth(Result<String, String>),
    UpLog(String),
    UpDone(Result<bool, String>),
}

pub struct App {
    // 首页：链接转换
    input: String,
    rows: Vec<Row>,
    head: String,
    // 首页：通道
    results: Vec<ProbeResult>,
    probing: Arc<Mutex<bool>>,
    slot: Arc<Mutex<Vec<ProbeResult>>>,
    checked_at: String,
    // 通用
    toast: Option<(String, f64)>,
    dark_titlebar_done: bool,
    view: View,
    // 搜索
    q: String,
    sort: u8,
    page: u32,
    sr: Option<gh::Page>,
    sr_err: Option<String>,
    sr_loading: bool,
    // 仓库详情
    detail: Option<gh::Detail>,
    detail_err: Option<String>,
    readme: Option<String>,
    readme_err: Option<String>,
    tree: Vec<gh::Entry>,
    tree_path: String,
    tree_err: Option<String>,
    file_open: Option<(String, String)>,
    tab: u8,
    // 网络事件
    tx: Sender<Ev>,
    rx: Receiver<Ev>,
    // 上传
    up_dir: String,
    up_repo: String,
    up_branch: String,
    up_msg: String,
    up_log: Vec<String>,
    up_running: bool,
    up_ok: Option<bool>,
    key_pub: String,
    auth: Option<Result<String, String>>,
    auth_checking: bool,
    endpoint: Option<(String, u16)>,
    git_ver: Option<String>,
    // 自截图（调试用）
    shot_path: Option<String>,
    shot_at: f64,
    shot_done: bool,
    shot_bottom: bool,
}

enum Action {
    Copy(String),
    Open(String),
}

/// 把系统标题栏也切成深色（Win10 1809+ 支持，失败则静默忽略）
/// 用 LoadLibrary/GetProcAddress 动态取 DwmSetWindowAttribute，
/// 避免链接期依赖 dwmapi 的导入库（GNU 目标自带库集里没有）。
fn dark_titlebar() {
    #[link(name = "user32")]
    extern "system" {
        fn FindWindowW(class: *const u16, name: *const u16) -> isize;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn LoadLibraryA(name: *const u8) -> isize;
        fn GetProcAddress(module: isize, name: *const u8) -> *const core::ffi::c_void;
    }
    let title: Vec<u16> = "connect-github"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        let h = FindWindowW(std::ptr::null(), title.as_ptr());
        if h == 0 {
            return;
        }
        let dll = LoadLibraryA(b"dwmapi.dll\0".as_ptr());
        if dll == 0 {
            return;
        }
        let proc = GetProcAddress(dll, b"DwmSetWindowAttribute\0".as_ptr());
        if proc.is_null() {
            return;
        }
        let set: unsafe extern "system" fn(isize, u32, *const i32, u32) -> i32 =
            std::mem::transmute(proc);
        let on: i32 = 1;
        if set(h, 20, &on, 4) != 0 {
            set(h, 19, &on, 4);
        }
    }
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, cfg: Config) -> Self {
        setup_look(&cc.egui_ctx);
        let (tx, rx) = std::sync::mpsc::channel();
        let mut app = App {
            input: String::new(),
            rows: Vec::new(),
            head: String::new(),
            results: Vec::new(),
            probing: Arc::new(Mutex::new(false)),
            slot: Arc::new(Mutex::new(Vec::new())),
            checked_at: String::from("检测中…"),
            toast: None,
            dark_titlebar_done: false,
            view: View::Home,
            q: String::new(),
            sort: 0,
            page: 1,
            sr: None,
            sr_err: None,
            sr_loading: false,
            detail: None,
            detail_err: None,
            readme: None,
            readme_err: None,
            tree: Vec::new(),
            tree_path: String::new(),
            tree_err: None,
            file_open: None,
            tab: 0,
            tx,
            rx,
            up_dir: String::new(),
            up_repo: String::new(),
            up_branch: String::from("main"),
            up_msg: String::from("update from GitHubAccess"),
            up_log: Vec::new(),
            up_running: false,
            up_ok: None,
            key_pub: String::new(),
            auth: None,
            auth_checking: false,
            endpoint: None,
            git_ver: None,
            shot_path: cfg.shot.as_ref().map(|s| s.0.clone()),
            shot_at: cfg.shot.as_ref().map(|s| s.1).unwrap_or(0.0),
            shot_done: false,
            shot_bottom: cfg.shot_bottom,
        };
        app.start_probe(cc.egui_ctx.clone());
        match cfg.init {
            Some(Init::Query(q)) => {
                app.q = q;
                app.start_search(&cc.egui_ctx);
            }
            Some(Init::Repo(f)) => {
                app.open_repo(&cc.egui_ctx, &f);
            }
            Some(Init::Files(f)) => {
                app.open_repo(&cc.egui_ctx, &f);
                app.tab = 1;
            }
            Some(Init::Upload) => {
                app.view = View::Upload;
                app.upload_init(&cc.egui_ctx);
            }
            None => {}
        }
        app
    }

    fn start_probe(&mut self, ctx: egui::Context) {
        if *self.probing.lock().unwrap() {
            return;
        }
        *self.probing.lock().unwrap() = true;
        self.slot.lock().unwrap().clear();
        self.results.clear();
        self.checked_at = String::from("检测中…");

        let slot = self.slot.clone();
        let flag = self.probing.clone();
        std::thread::spawn(move || {
            let r = channels::probe_all();
            *slot.lock().unwrap() = r;
            *flag.lock().unwrap() = false;
            ctx.request_repaint();
        });
    }

    fn start_search(&mut self, ctx: &egui::Context) {
        let q = self.q.trim().to_string();
        if q.is_empty() {
            return;
        }
        self.q = q.clone();
        self.sr = None;
        self.sr_err = None;
        self.sr_loading = true;
        self.page = 1;
        self.view = View::Search;
        let sort = match self.sort {
            1 => "stars",
            2 => "updated",
            _ => "",
        }
        .to_string();
        let tx = self.tx.clone();
        let c = ctx.clone();
        std::thread::spawn(move || {
            let r = gh::search(&q, &sort, 1);
            let _ = tx.send(Ev::Search(r));
            c.request_repaint();
        });
        ctx.request_repaint();
    }

    fn goto_page(&mut self, ctx: &egui::Context, page: u32) {
        if page == 0 {
            return;
        }
        self.page = page;
        self.sr = None;
        self.sr_err = None;
        self.sr_loading = true;
        let q = self.q.clone();
        let sort = match self.sort {
            1 => "stars",
            2 => "updated",
            _ => "",
        }
        .to_string();
        let tx = self.tx.clone();
        let c = ctx.clone();
        std::thread::spawn(move || {
            let r = gh::search(&q, &sort, page);
            let _ = tx.send(Ev::Search(r));
            c.request_repaint();
        });
        ctx.request_repaint();
    }

    fn open_repo(&mut self, ctx: &egui::Context, full: &str) {
        self.view = View::Repo;
        self.detail = None;
        self.detail_err = None;
        self.readme = None;
        self.readme_err = None;
        self.tree.clear();
        self.tree_path.clear();
        self.tree_err = None;
        self.file_open = None;
        self.tab = 0;

        let tx = self.tx.clone();
        let c = ctx.clone();
        let f = full.to_string();
        std::thread::spawn(move || match gh::repo(&f) {
            Ok(d) => {
                let branch = if d.branch.is_empty() {
                    "main".to_string()
                } else {
                    d.branch.clone()
                };
                let _ = tx.send(Ev::Detail(Ok(d)));
                c.request_repaint();
                let _ = tx.send(Ev::Readme(gh::readme(&f)));
                c.request_repaint();
                let _ = tx.send(Ev::Tree(gh::tree(&f, "", &branch)));
                c.request_repaint();
            }
            Err(e) => {
                let _ = tx.send(Ev::Detail(Err(e)));
                c.request_repaint();
            }
        });
        ctx.request_repaint();
    }

    fn enter_dir(&mut self, ctx: &egui::Context, path: &str) {
        let full = match &self.detail {
            Some(d) => d.full_name.clone(),
            None => return,
        };
        let branch = self
            .detail
            .as_ref()
            .map(|d| d.branch.clone())
            .unwrap_or_else(|| "main".to_string());
        self.tree_path = path.to_string();
        self.tree.clear();
        self.tree_err = None;
        self.file_open = None;
        let tx = self.tx.clone();
        let c = ctx.clone();
        let p = path.to_string();
        std::thread::spawn(move || {
            let r = gh::tree(&full, &p, &branch);
            let _ = tx.send(Ev::Tree(r));
            c.request_repaint();
        });
        ctx.request_repaint();
    }

    fn open_file(&mut self, ctx: &egui::Context, path: &str) {
        let full = match &self.detail {
            Some(d) => d.full_name.clone(),
            None => return,
        };
        let branch = self
            .detail
            .as_ref()
            .map(|d| d.branch.clone())
            .unwrap_or_else(|| "main".to_string());
        self.tab = 1;
        self.file_open = None;
        let tx = self.tx.clone();
        let c = ctx.clone();
        let p = path.to_string();
        std::thread::spawn(move || {
            let r = gh::file(&full, &p, &branch).map(|body| (p.clone(), body));
            let _ = tx.send(Ev::File(r));
            c.request_repaint();
        });
        ctx.request_repaint();
    }

    fn upload_init(&mut self, ctx: &egui::Context) {
        let tx = self.tx.clone();
        let c = ctx.clone();
        std::thread::spawn(move || {
            let git = crate::ssh::git_available();
            let ep = crate::ssh::pick_endpoint();
            match crate::ssh::ensure_key() {
                Ok(pk) => {
                    let _ = tx.send(Ev::UpInit(Ok((pk, ep, git))));
                }
                Err(e) => {
                    let _ = tx.send(Ev::UpInit(Err(e)));
                }
            }
            c.request_repaint();
        });
        ctx.request_repaint();
    }

    fn upload_check_auth(&mut self, ctx: &egui::Context) {
        let ep = match self.endpoint.clone() {
            Some(e) => e,
            None => {
                self.auth = Some(Err("还没找到可连的 SSH 入口".into()));
                return;
            }
        };
        self.auth_checking = true;
        self.auth = None;
        let tx = self.tx.clone();
        let c = ctx.clone();
        std::thread::spawn(move || {
            let r = crate::ssh::test_auth(&ep.0, ep.1);
            let _ = tx.send(Ev::UpAuth(r));
            c.request_repaint();
        });
        ctx.request_repaint();
    }

    fn upload_push(&mut self, ctx: &egui::Context) {
        if self.up_running {
            return;
        }
        let ep = match self.endpoint.clone() {
            Some(e) => e,
            None => {
                self.up_log.push(String::from("没有可用的 SSH 入口，先点「重新检测」"));
                return;
            }
        };
        if self.up_dir.trim().is_empty() || self.up_repo.trim().is_empty() {
            self.up_log.push(String::from("请先选好本地目录和目标仓库"));
            return;
        }
        let dir = self.up_dir.trim().to_string();
        let repo = self.up_repo.trim().trim_start_matches("https://github.com/").to_string();
        let repo = repo.trim_end_matches(".git").to_string();
        let br = self.up_branch.clone();
        let msg = self.up_msg.clone();
        self.up_running = true;
        self.up_ok = None;
        self.up_log.clear();

        let tx = self.tx.clone();
        let c = ctx.clone();
        let cmd = crate::ssh::git_ssh_command(&crate::ssh::key_path(), &ep.0, ep.1);
        std::thread::spawn(move || {
            let mut send = |m: String| {
                let _ = tx.send(Ev::UpLog(m));
                c.request_repaint();
            };
            let r = crate::upload::push_folder(
                &dir, &repo, &br, &msg, &ep.0, ep.1, &cmd, &mut send,
            );
            let _ = tx.send(Ev::UpDone(Ok(r.ok)));
            c.request_repaint();
        });
        ctx.request_repaint();
    }

    fn recompute(&mut self) {        match links::parse(&self.input) {
            Some(p) => {
                self.rows = links::rows(&p);
                self.head = format!("{} / {}  ·  {}", p.owner, p.repo, p.kind.label());
            }
            None => {
                self.rows.clear();
                self.head = if self.input.trim().is_empty() {
                    String::new()
                } else {
                    String::from("没看懂这个链接。支持 https://github.com/owner/repo 或 owner/repo")
                };
            }
        }
    }

    fn toast(&mut self, msg: &str, now: f64) {
        self.toast = Some((msg.to_string(), now));
    }

    fn drain_events(&mut self) {
        while let Ok(ev) = self.rx.try_recv() {
            match ev {
                Ev::Search(r) => {
                    self.sr_loading = false;
                    match r {
                        Ok(p) => {
                            self.sr = Some(p);
                            self.sr_err = None;
                        }
                        Err(e) => self.sr_err = Some(e),
                    }
                }
                Ev::Detail(r) => match r {
                    Ok(d) => {
                        self.detail = Some(d);
                        self.detail_err = None;
                    }
                    Err(e) => self.detail_err = Some(e),
                },
                Ev::Readme(r) => match r {
                    Ok(t) => {
                        self.readme = Some(t);
                        self.readme_err = None;
                    }
                    Err(e) => self.readme_err = Some(e),
                },
                Ev::Tree(r) => match r {
                    Ok(t) => {
                        self.tree = t;
                        self.tree_err = None;
                    }
                    Err(e) => {
                        self.tree.clear();
                        self.tree_err = Some(e);
                    }
                },
                Ev::File(r) => match r {
                    Ok(v) => {
                        self.file_open = Some(v);
                        self.tree_err = None;
                    }
                    Err(e) => self.tree_err = Some(e),
                },
                Ev::UpInit(r) => match r {
                    Ok((pk, ep, git)) => {
                        self.key_pub = pk;
                        self.endpoint = ep;
                        self.git_ver = git;
                    }
                    Err(e) => {
                        self.up_log.push(format!("初始化失败：{}", e));
                    }
                },
                Ev::UpAuth(r) => {
                    self.auth_checking = false;
                    self.auth = Some(r);
                }
                Ev::UpLog(m) => self.up_log.push(m),
                Ev::UpDone(r) => {
                    self.up_running = false;
                    self.up_ok = r.ok();
                }
            }
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let now = ctx.input(|i| i.time);

        if !self.dark_titlebar_done {
            self.dark_titlebar_done = true;
            dark_titlebar();
        }

        self.drain_events();

        // 取后台探测结果
        if !*self.probing.lock().unwrap() {
            let got = self.slot.lock().unwrap().clone();
            if !got.is_empty() && self.results.len() != got.len() {
                self.results = got;
                let alive = self.results.iter().filter(|r| r.ok).count();
                self.checked_at = format!("可用 {} / {} 条通道", alive, self.results.len());
            }
        }

        if self.probing.lock().map(|g| *g).unwrap_or(false) {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        } else {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }

        let mut action: Option<Action> = None;
        let mut recheck = false;
        let mut want_search = false;
        let mut want_page: Option<u32> = None;
        let mut want_repo: Option<String> = None;
        let mut want_dir: Option<String> = None;
        let mut want_file: Option<String> = None;
        let mut want_auth = false;
        let mut want_upinit = false;
        let mut want_pick = false;
        let mut want_push = false;
        let mut want_upload = false;

        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(C_BG))
            .show(ctx, |ui| {
                let mut sa = egui::ScrollArea::vertical().auto_shrink([false, false]);
                if self.shot_bottom {
                    sa = sa.stick_to_bottom(true);
                }
                sa.show(ui, |ui| {
                        ui.add_space(18.0);
                        ui.horizontal(|ui| {
                            ui.add_space(20.0);
                            ui.vertical(|ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 0.0;
                                    ui.label(
                                        egui::RichText::new("connect")
                                            .size(22.0)
                                            .strong()
                                            .color(C_TXT),
                                    );
                                    ui.label(
                                        egui::RichText::new("-github")
                                            .size(22.0)
                                            .strong()
                                            .color(C_OK),
                                    );
                                    ui.add_space(8.0);
                                    ui.label(
                                        egui::RichText::new(match self.view {
                                            View::Home => "面板",
                                            View::Search => "搜索",
                                            View::Repo => "项目",
                                            View::Upload => "上传",
                                        })
                                        .size(22.0)
                                        .strong()
                                        .color(C_TXT),
                                    );
                                });
                                ui.label(
                                    egui::RichText::new(
                                        "零侵入：不改 hosts、不动系统代理、不装驱动。搜关键词找项目，或粘贴链接换通道。",
                                    )
                                    .size(12.5)
                                    .color(C_DIM),
                                );
                            });
                        });
                        ui.add_space(16.0);

                        ui.horizontal(|ui| {
                            ui.add_space(20.0);
                            ui.vertical(|ui| {
                                ui.set_max_width((ui.available_width() - 40.0).max(320.0));

                                match self.view {
                                    View::Home => {
                                        // ---- 搜索仓库 ----
                                        card(ui, |ui| {
                                            section_title(ui, "搜索项目");
                                            ui.label(
                                                egui::RichText::new(
                                                    "输入关键词，从 GitHub 全站找项目。点开就能读 README、翻源码，不用登录、不用梯子。",
                                                )
                                                .size(11.5)
                                                .color(C_DIM),
                                            );
                                            ui.add_space(8.0);

                                            ui.horizontal(|ui| {
                                                let w = (ui.available_width() - 90.0).max(200.0);
                                                let resp = ui.add_sized(
                                                    [w, 34.0],
                                                    egui::TextEdit::singleline(&mut self.q)
                                                        .hint_text(
                                                            "搜关键词，例如：视频剪辑、markdown、rust gui",
                                                        )
                                                        .margin(egui::Margin::symmetric(10.0, 8.0)),
                                                );
                                                if resp.lost_focus()
                                                    && ui.input(|i| i.key_pressed(egui::Key::Enter))
                                                {
                                                    want_search = true;
                                                }
                                                if ui
                                                    .add(
                                                        egui::Button::new(
                                                            egui::RichText::new("搜索")
                                                                .size(13.0)
                                                                .color(egui::Color32::WHITE),
                                                        )
                                                        .fill(C_ACCENT)
                                                        .rounding(egui::Rounding::same(6.0))
                                                        .min_size(egui::vec2(76.0, 34.0)),
                                                    )
                                                    .clicked()
                                                {
                                                    want_search = true;
                                                }
                                            });

                                            ui.add_space(8.0);
                                            ui.horizontal_wrapped(|ui| {
                                                for (i, label) in
                                                    ["最佳匹配", "最多星", "最近更新"].iter().enumerate()
                                                {
                                                    if ui
                                                        .selectable_label(self.sort == i as u8, *label)
                                                        .clicked()
                                                    {
                                                        self.sort = i as u8;
                                                    }
                                                }
                                                ui.add_space(10.0);
                                                ui.label(
                                                    egui::RichText::new("试试：")
                                                        .size(11.0)
                                                        .color(C_DIM),
                                                );
                                                for kw in SUGGEST {
                                                    if small_button(ui, kw) {
                                                        self.q = kw.to_string();
                                                        want_search = true;
                                                    }
                                                }
                                            });

                                            ui.add_space(10.0);
                                            ui.horizontal(|ui| {
                                                if ui
                                                    .add(
                                                        egui::Button::new(
                                                            egui::RichText::new("↑ 上传本地项目到 GitHub")
                                                                .size(12.0)
                                                                .color(C_TXT),
                                                        )
                                                        .fill(egui::Color32::from_rgb(24, 36, 52))
                                                        .stroke(egui::Stroke::new(1.0_f32, C_LINE))
                                                        .rounding(egui::Rounding::same(6.0))
                                                        .min_size(egui::vec2(200.0, 28.0)),
                                                    )
                                                    .clicked()
                                                {
                                                    want_upload = true;
                                                }
                                                ui.label(
                                                    egui::RichText::new(
                                                        "走 SSH 推送，不用梯子；第一次要添加一次公钥",
                                                    )
                                                    .size(10.5)
                                                    .color(C_DIM),
                                                );
                                            });
                                        });

                                        ui.add_space(12.0);

                                        // ---- 通道状态 ----
                                        card(ui, |ui| {
                                            section_title(ui, "通道状态");
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    egui::RichText::new(&self.checked_at)
                                                        .size(11.5)
                                                        .color(C_DIM),
                                                );
                                                ui.add_space(8.0);
                                                if small_button(ui, "重新检测") {
                                                    recheck = true;
                                                }
                                            });
                                            ui.add_space(8.0);

                                            if self.results.is_empty() {
                                                ui.label(
                                                    egui::RichText::new("正在探测…")
                                                        .size(12.0)
                                                        .color(C_DIM),
                                                );
                                            }
                                            for r in &self.results {
                                                ui.horizontal(|ui| {
                                                    dot(ui, r.ok);
                                                    ui.add_sized(
                                                        [150.0, 18.0],
                                                        egui::Label::new(
                                                            egui::RichText::new(&r.name)
                                                                .size(12.5)
                                                                .strong()
                                                                .color(C_TXT),
                                                        ),
                                                    );
                                                    ui.add(
                                                        egui::Label::new(
                                                            egui::RichText::new(&r.desc)
                                                                .size(11.5)
                                                                .color(C_DIM),
                                                        )
                                                        .wrap(),
                                                    );
                                                    ui.with_layout(
                                                        egui::Layout::right_to_left(
                                                            egui::Align::Center,
                                                        ),
                                                        |ui| {
                                                            let t = if r.ok {
                                                                format!("{} ms", r.ms)
                                                            } else {
                                                                String::from("不可用")
                                                            };
                                                            ui.label(
                                                                egui::RichText::new(t)
                                                                    .size(11.5)
                                                                    .color(if r.ok { C_DIM } else { C_BAD }),
                                                            );
                                                        },
                                                    );
                                                });
                                            }
                                        });

                                        ui.add_space(12.0);

                                        // ---- 链接转换 ----
                                        card(ui, |ui| {
                                            section_title(ui, "链接转换");
                                            ui.label(
                                                egui::RichText::new(
                                                    "支持仓库主页、blob 文件页、raw 链接、releases 下载、archive 源码包、git@ 地址、owner/repo 简写",
                                                )
                                                .size(11.5)
                                                .color(C_DIM),
                                            );
                                            ui.add_space(6.0);

                                            let resp = ui.add(
                                                egui::TextEdit::singleline(&mut self.input)
                                                    .hint_text(
                                                        "粘贴 GitHub 链接，例如 https://github.com/torvalds/linux",
                                                    )
                                                    .desired_width(f32::INFINITY)
                                                    .font(egui::TextStyle::Monospace)
                                                    .margin(egui::Margin::symmetric(10.0, 8.0)),
                                            );
                                            if resp.changed() {
                                                self.recompute();
                                            }

                                            if !self.head.is_empty() {
                                                ui.add_space(6.0);
                                                ui.label(
                                                    egui::RichText::new(&self.head)
                                                        .size(11.5)
                                                        .color(C_ACCENT),
                                                );
                                            }

                                            if !self.rows.is_empty() {
                                                ui.add_space(10.0);
                                                for row in &self.rows {
                                                    egui::Frame::none()
                                                        .fill(C_ROW)
                                                        .stroke(egui::Stroke::new(1.0_f32, C_LINE))
                                                        .rounding(egui::Rounding::same(8.0))
                                                        .inner_margin(egui::Margin::symmetric(12.0, 9.0))
                                                        .show(ui, |ui| {
                                                            ui.horizontal(|ui| {
                                                                badge(ui, row.tag, row.kind);
                                                                ui.with_layout(
                                                                    egui::Layout::right_to_left(
                                                                        egui::Align::Center,
                                                                    ),
                                                                    |ui| {
                                                                        if row.kind != RowKind::Command
                                                                            && small_button(ui, "打开")
                                                                        {
                                                                            action = Some(Action::Open(
                                                                                row.text.clone(),
                                                                            ));
                                                                        }
                                                                        if small_button(ui, "复制") {
                                                                            action = Some(Action::Copy(
                                                                                row.text.clone(),
                                                                            ));
                                                                        }
                                                                    },
                                                                );
                                                            });
                                                            ui.add_space(3.0);
                                                            ui.add(
                                                                egui::Label::new(
                                                                    egui::RichText::new(&row.text)
                                                                        .monospace()
                                                                        .size(12.0)
                                                                        .color(C_TXT),
                                                                )
                                                                .wrap(),
                                                            );
                                                            if !row.note.is_empty() {
                                                                ui.label(
                                                                    egui::RichText::new(row.note)
                                                                        .size(11.0)
                                                                        .color(C_DIM),
                                                                );
                                                            }
                                                        });
                                                    ui.add_space(7.0);
                                                }
                                            }
                                        });

                                        ui.add_space(12.0);

                                        // ---- 常用仓库 ----
                                        card(ui, |ui| {
                                            section_title(ui, "常用仓库直达");
                                            ui.label(
                                                egui::RichText::new(
                                                    "点一下直接在软件里看 README 和源码，不用跳浏览器",
                                                )
                                                .size(11.5)
                                                .color(C_DIM),
                                            );
                                            ui.add_space(8.0);
                                            egui::Grid::new("quick_grid")
                                                .num_columns(3)
                                                .spacing([8.0, 8.0])
                                                .show(ui, |ui| {
                                                    for (i, (repo, label)) in QUICK.iter().enumerate() {
                                                        let r = egui::Frame::none()
                                                            .fill(C_ROW)
                                                            .stroke(egui::Stroke::new(1.0_f32, C_LINE))
                                                            .rounding(egui::Rounding::same(8.0))
                                                            .inner_margin(egui::Margin::symmetric(10.0, 8.0))
                                                            .show(ui, |ui| {
                                                                ui.set_min_width(190.0);
                                                                ui.vertical(|ui| {
                                                                    ui.label(
                                                                        egui::RichText::new(*repo)
                                                                            .size(12.0)
                                                                            .strong()
                                                                            .color(C_TXT),
                                                                    );
                                                                    ui.label(
                                                                        egui::RichText::new(*label)
                                                                            .size(10.5)
                                                                            .color(C_DIM),
                                                                    );
                                                                });
                                                            })
                                                            .response;
                                                        if r.interact(egui::Sense::click()).clicked() {
                                                            want_repo = Some(repo.to_string());
                                                        }
                                                        if (i + 1) % 3 == 0 {
                                                            ui.end_row();
                                                        }
                                                    }
                                                });
                                        });

                                        ui.add_space(12.0);

                                        // ---- 边界 ----
                                        card(ui, |ui| {
                                            section_title(ui, "使用边界");
                                            let lines = [
                                                ("能做到", "搜项目、读 README、翻源码目录与文件、看通道状态、转换下载链接、git clone；走 SSH 还能 push"),
                                                ("做不到", "登录 GitHub、提 Issue / PR、看 Actions 日志、看 Issue 讨论区"),
                                                ("为什么", "本机到 github.com 的 DNS 被污染、TLS 握手被切断，直连一律失败；本方案靠第三方中转节点绕过，节点只搬内容，搬不了整站交互"),
                                                ("限流了", "GitHub 匿名接口每小时 60 次、搜索每分钟 10 次。报 HTTP 403 时等一分钟再搜"),
                                                ("失效了", "任何第三方节点都会过期。点「重新检测」，红灯的通道换掉，绿灯的继续用"),
                                            ];
                                            for (k, v) in lines {
                                                ui.horizontal_wrapped(|ui| {
                                                    ui.label(
                                                        egui::RichText::new(k)
                                                            .size(11.5)
                                                            .strong()
                                                            .color(C_TXT),
                                                    );
                                                    ui.label(
                                                        egui::RichText::new(v).size(11.5).color(C_DIM),
                                                    );
                                                });
                                            }
                                        });

                                        ui.add_space(12.0);

                                        // ---- 关于 ----
                                        card(ui, |ui| {
                                            section_title(ui, "关于 connect-github");
                                            ui.add(
                                                egui::Label::new(
                                                    egui::RichText::new(
                                                        "一个不用梯子、不用 VPN 就能用 GitHub 的 Windows 工具。搜关键词找项目、读 README、翻源码，还能把本地项目推上去。单个 exe 双击即用：不装驱动、不改 hosts、不动系统代理。",
                                                    )
                                                    .size(11.5)
                                                    .color(C_DIM),
                                                )
                                                .wrap(),
                                            );
                                            ui.add_space(10.0);
                                            ui.horizontal_wrapped(|ui| {
                                                ui.label(
                                                    egui::RichText::new("作者")
                                                        .size(11.5)
                                                        .strong()
                                                        .color(C_TXT),
                                                );
                                                ui.label(
                                                    egui::RichText::new("白乌龟")
                                                        .size(11.5)
                                                        .color(C_DIM),
                                                );
                                                ui.add_space(14.0);
                                                ui.label(
                                                    egui::RichText::new("联系")
                                                        .size(11.5)
                                                        .strong()
                                                        .color(C_TXT),
                                                );
                                                ui.label(
                                                    egui::RichText::new("3147184593@qq.com")
                                                        .size(11.5)
                                                        .color(C_DIM),
                                                );
                                            });
                                            ui.add_space(6.0);
                                            ui.horizontal_wrapped(|ui| {
                                                ui.label(
                                                    egui::RichText::new("声明")
                                                        .size(11.5)
                                                        .strong()
                                                        .color(C_BAD),
                                                );
                                                ui.label(
                                                    egui::RichText::new(
                                                        "本项目完全公开，禁止任何形式的二次收费或倒卖。",
                                                    )
                                                    .size(11.5)
                                                    .color(C_DIM),
                                                );
                                            });
                                        });
                                    }

                                    View::Search => {
                                        // ---- 搜索栏 ----
                                        ui.horizontal(|ui| {
                                            if small_button(ui, "← 返回") {
                                                self.view = View::Home;
                                            }
                                            let w = (ui.available_width() - 90.0).max(180.0);
                                            let resp = ui.add_sized(
                                                [w, 32.0],
                                                egui::TextEdit::singleline(&mut self.q)
                                                    .hint_text("搜关键词")
                                                    .margin(egui::Margin::symmetric(10.0, 7.0)),
                                            );
                                            if resp.lost_focus()
                                                && ui.input(|i| i.key_pressed(egui::Key::Enter))
                                            {
                                                want_search = true;
                                            }
                                            if ui
                                                .add(
                                                    egui::Button::new(
                                                        egui::RichText::new("搜索")
                                                            .size(13.0)
                                                            .color(egui::Color32::WHITE),
                                                    )
                                                    .fill(C_ACCENT)
                                                    .rounding(egui::Rounding::same(6.0))
                                                    .min_size(egui::vec2(72.0, 32.0)),
                                                )
                                                .clicked()
                                            {
                                                want_search = true;
                                            }
                                        });
                                        ui.add_space(6.0);
                                        ui.horizontal_wrapped(|ui| {
                                            for (i, label) in
                                                ["最佳匹配", "最多星", "最近更新"].iter().enumerate()
                                            {
                                                if ui
                                                    .selectable_label(self.sort == i as u8, *label)
                                                    .clicked()
                                                    && self.sort != i as u8
                                                {
                                                    self.sort = i as u8;
                                                    want_search = true;
                                                }
                                            }
                                        });
                                        ui.add_space(12.0);

                                        if self.sr_loading {
                                            ui.label(
                                                egui::RichText::new("正在搜索…")
                                                    .size(12.5)
                                                    .color(C_DIM),
                                            );
                                        }
                                        if let Some(e) = &self.sr_err {
                                            ui.label(
                                                egui::RichText::new(format!("搜索失败：{}", e))
                                                    .size(12.5)
                                                    .color(C_BAD),
                                            );
                                        }

                                        if let Some(p) = &self.sr {
                                            let total_pages =
                                                ((p.total as f64) / (gh::PER_PAGE as f64)).ceil() as u32;
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    egui::RichText::new(format!(
                                                        "共 {} 个仓库 · 第 {} / {} 页",
                                                        p.total,
                                                        self.page,
                                                        total_pages.max(1)
                                                    ))
                                                    .size(11.5)
                                                    .color(C_DIM),
                                                );
                                            });
                                            ui.add_space(8.0);

                                            let items = p.items.clone();
                                            if items.is_empty() {
                                                ui.label(
                                                    egui::RichText::new(
                                                        "没搜到。换个关键词，或把搜索词写简单一点。",
                                                    )
                                                    .size(12.5)
                                                    .color(C_DIM),
                                                );
                                            }

                                            for it in &items {
                                                egui::Frame::none()
                                                    .fill(C_ROW)
                                                    .stroke(egui::Stroke::new(1.0_f32, C_LINE))
                                                    .rounding(egui::Rounding::same(9.0))
                                                    .inner_margin(egui::Margin::symmetric(13.0, 11.0))
                                                    .show(ui, |ui| {
                                                        ui.horizontal(|ui| {
                                                            ui.label(
                                                                egui::RichText::new(&it.full_name)
                                                                    .size(14.0)
                                                                    .strong()
                                                                    .color(C_ACCENT),
                                                            );
                                                            if it.archived {
                                                                ui.label(
                                                                    egui::RichText::new("已归档")
                                                                        .size(10.0)
                                                                        .color(C_BAD),
                                                                );
                                                            }
                                                            ui.with_layout(
                                                                egui::Layout::right_to_left(
                                                                    egui::Align::Center,
                                                                ),
                                                                |ui| {
                                                                    ui.label(
                                                                        egui::RichText::new(format!(
                                                                            "★ {}",
                                                                            fmt_num(it.stars)
                                                                        ))
                                                                        .size(12.0)
                                                                        .color(C_STAR),
                                                                    );
                                                                },
                                                            );
                                                        });
                                                        if !it.desc.is_empty() {
                                                            ui.add_space(2.0);
                                                            ui.add(
                                                                egui::Label::new(
                                                                    egui::RichText::new(&it.desc)
                                                                        .size(12.0)
                                                                        .color(C_DIM),
                                                                )
                                                                .wrap(),
                                                            );
                                                        }
                                                        ui.add_space(6.0);
                                                        ui.horizontal(|ui| {
                                                            let mut meta = String::new();
                                                            if !it.lang.is_empty() {
                                                                meta.push_str(&it.lang);
                                                            }
                                                            if it.updated.len() >= 10 {
                                                                if !meta.is_empty() {
                                                                    meta.push_str(" · ");
                                                                }
                                                                meta.push_str("更新 ");
                                                                meta.push_str(&it.updated[..10]);
                                                            }
                                                            ui.label(
                                                                egui::RichText::new(meta)
                                                                    .size(11.0)
                                                                    .color(C_DIM),
                                                            );
                                                            ui.with_layout(
                                                                egui::Layout::right_to_left(
                                                                    egui::Align::Center,
                                                                ),
                                                                |ui| {
                                                                    if small_button(ui, "复制 clone") {
                                                                        action = Some(Action::Copy(
                                                                            format!(
                                                                                "git clone https://gh-proxy.com/https://github.com/{}.git",
                                                                                it.full_name
                                                                            ),
                                                                        ));
                                                                    }
                                                                    if small_button(ui, "镜像页") {
                                                                        action = Some(Action::Open(
                                                                            gh::mirror_url(&it.full_name),
                                                                        ));
                                                                    }
                                                                    if small_button(ui, "查看") {
                                                                        want_repo =
                                                                            Some(it.full_name.clone());
                                                                    }
                                                                },
                                                            );
                                                        });
                                                    });
                                                ui.add_space(8.0);
                                            }

                                            // 分页
                                            if total_pages > 1 {
                                                ui.add_space(4.0);
                                                ui.horizontal(|ui| {
                                                    if self.page > 1 && small_button(ui, "« 上一页") {
                                                        want_page = Some(self.page - 1);
                                                    }
                                                    ui.label(
                                                        egui::RichText::new(format!(
                                                            "{} / {}",
                                                            self.page, total_pages
                                                        ))
                                                        .size(11.5)
                                                        .color(C_DIM),
                                                    );
                                                    if self.page < total_pages
                                                        && small_button(ui, "下一页 »")
                                                    {
                                                        want_page = Some(self.page + 1);
                                                    }
                                                });
                                            }
                                        }
                                    }

                                    View::Repo => {
                                        ui.horizontal(|ui| {
                                            if small_button(ui, "← 返回") {
                                                self.view = if self.sr.is_some() {
                                                    View::Search
                                                } else {
                                                    View::Home
                                                };
                                            }
                                        });
                                        ui.add_space(8.0);

                                        if let Some(e) = &self.detail_err {
                                            ui.label(
                                                egui::RichText::new(format!("打不开这个项目：{}", e))
                                                    .size(12.5)
                                                    .color(C_BAD),
                                            );
                                        }

                                        if let Some(d) = &self.detail {
                                            let full = d.full_name.clone();
                                            let branch = d.branch.clone();
                                            let desc = d.desc.clone();
                                            let lang = d.lang.clone();
                                            let lic = d.license.clone();
                                            let upd = d.updated.clone();
                                            let stars = d.stars;
                                            let forks = d.forks;
                                            let issues = d.issues;
                                            let size_kb = d.size_kb;
                                            let archived = d.archived;
                                            let homepage = d.homepage.clone();
                                            let topics = d.topics.clone();

                                            card(ui, |ui| {
                                                ui.horizontal(|ui| {
                                                    ui.label(
                                                        egui::RichText::new(&full)
                                                            .size(19.0)
                                                            .strong()
                                                            .color(C_TXT),
                                                    );
                                                    if archived {
                                                        ui.label(
                                                            egui::RichText::new("已归档")
                                                                .size(10.5)
                                                                .color(C_BAD),
                                                        );
                                                    }
                                                });
                                                if !desc.is_empty() {
                                                    ui.add_space(3.0);
                                                    ui.add(
                                                        egui::Label::new(
                                                            egui::RichText::new(&desc)
                                                                .size(12.5)
                                                                .color(C_DIM),
                                                        )
                                                        .wrap(),
                                                    );
                                                }
                                                ui.add_space(8.0);
                                                ui.horizontal_wrapped(|ui| {
                                                    ui.label(
                                                        egui::RichText::new(format!(
                                                            "★ {}",
                                                            fmt_num(stars)
                                                        ))
                                                        .size(12.5)
                                                        .color(C_STAR),
                                                    );
                                                    ui.label(
                                                        egui::RichText::new(format!(
                                                            "  Fork {}  |  问题 {}  |  {} KB",
                                                            fmt_num(forks),
                                                            issues,
                                                            size_kb
                                                        ))
                                                        .size(12.0)
                                                        .color(C_DIM),
                                                    );
                                                    if !lang.is_empty() {
                                                        ui.label(
                                                            egui::RichText::new(format!("  |  {}", lang))
                                                                .size(12.0)
                                                                .color(C_DIM),
                                                        );
                                                    }
                                                    if !lic.is_empty() && lic != "NOASSERTION" {
                                                        ui.label(
                                                            egui::RichText::new(format!("  |  {}", lic))
                                                                .size(12.0)
                                                                .color(C_DIM),
                                                        );
                                                    }
                                                    if !upd.is_empty() {
                                                        ui.label(
                                                            egui::RichText::new(format!(
                                                                "  |  更新 {}",
                                                                upd
                                                            ))
                                                            .size(12.0)
                                                            .color(C_DIM),
                                                        );
                                                    }
                                                });
                                                if !topics.is_empty() {
                                                    ui.add_space(6.0);
                                                    ui.horizontal_wrapped(|ui| {
                                                        for t in &topics {
                                                            egui::Frame::none()
                                                                .fill(egui::Color32::from_rgb(24, 36, 52))
                                                                .rounding(egui::Rounding::same(20.0))
                                                                .inner_margin(egui::Margin::symmetric(8.0, 2.0))
                                                                .show(ui, |ui| {
                                                                    ui.label(
                                                                        egui::RichText::new(t)
                                                                            .size(10.5)
                                                                            .color(C_ACCENT),
                                                                    );
                                                                });
                                                        }
                                                    });
                                                }
                                                ui.add_space(10.0);
                                                ui.horizontal_wrapped(|ui| {
                                                    if small_button(ui, "镜像网页") {
                                                        action = Some(Action::Open(
                                                            gh::mirror_url(&full),
                                                        ));
                                                    }
                                                    if small_button(ui, "GitHub 原页") {
                                                        action = Some(Action::Open(
                                                            gh::proxy_page(&full),
                                                        ));
                                                    }
                                                    if small_button(ui, "复制 clone") {
                                                        action = Some(Action::Copy(format!(
                                                            "git clone https://gh-proxy.com/https://github.com/{}.git",
                                                            full
                                                        )));
                                                    }
                                                    if small_button(ui, "下载源码 zip") {
                                                        action = Some(Action::Open(gh::zip_url(
                                                            &full, &branch,
                                                        )));
                                                    }
                                                    if !homepage.is_empty()
                                                        && small_button(ui, "项目官网")
                                                    {
                                                        action = Some(Action::Open(homepage.clone()));
                                                    }
                                                });
                                            });

                                            ui.add_space(10.0);

                                            // Tab
                                            ui.horizontal(|ui| {
                                                if ui
                                                    .selectable_label(self.tab == 0, "README")
                                                    .clicked()
                                                {
                                                    self.tab = 0;
                                                }
                                                if ui
                                                    .selectable_label(self.tab == 1, "源码文件")
                                                    .clicked()
                                                {
                                                    self.tab = 1;
                                                }
                                            });
                                            ui.add_space(6.0);

                                            card(ui, |ui| {
                                                if self.tab == 0 {
                                                    if let Some(t) = &self.readme {
                                                        let text = clean_md(t);
                                                        egui::ScrollArea::vertical()
                                                            .id_source("readme_view")
                                                            .max_height(420.0)
                                                            .min_scrolled_height(320.0)
                                                            .auto_shrink([false, false])
                                                            .show(ui, |ui| {
                                                                ui.add(
                                                                    egui::Label::new(
                                                                        egui::RichText::new(&text)
                                                                            .size(12.0)
                                                                            .color(C_TXT),
                                                                    )
                                                                    .wrap()
                                                                    .selectable(true),
                                                                );
                                                            });
                                                    } else if let Some(e) = &self.readme_err {
                                                        ui.label(
                                                            egui::RichText::new(format!(
                                                                "README：{}",
                                                                e
                                                            ))
                                                            .size(12.0)
                                                            .color(C_DIM),
                                                        );
                                                    } else {
                                                        ui.label(
                                                            egui::RichText::new("正在读取 README…")
                                                                .size(12.0)
                                                                .color(C_DIM),
                                                        );
                                                    }
                                                } else {
                                                    // 面包屑
                                                    ui.horizontal_wrapped(|ui| {
                                                        if small_button(ui, "/ 根目录") {
                                                            want_dir = Some(String::new());
                                                        }
                                                        let parts: Vec<&str> = self
                                                            .tree_path
                                                            .split('/')
                                                            .filter(|s| !s.is_empty())
                                                            .collect();
                                                        let mut acc = String::new();
                                                        for p in parts {
                                                            acc.push_str(p);
                                                            ui.label(
                                                                egui::RichText::new("/")
                                                                    .size(11.5)
                                                                    .color(C_DIM),
                                                            );
                                                            if small_button(ui, p) {
                                                                want_dir = Some(acc.clone());
                                                            }
                                                            acc.push('/');
                                                        }
                                                    });
                                                    ui.add_space(6.0);

                                                    if let Some(e) = &self.tree_err {
                                                        ui.label(
                                                            egui::RichText::new(e)
                                                                .size(12.0)
                                                                .color(C_BAD),
                                                        );
                                                    }

                                                    if self.file_open.is_some() {
                                                        if let Some((path, body)) =
                                                            self.file_open.clone()
                                                        {
                                                            ui.horizontal(|ui| {
                                                                ui.label(
                                                                    egui::RichText::new(&path)
                                                                        .size(12.0)
                                                                        .strong()
                                                                        .color(C_ACCENT),
                                                                );
                                                                if small_button(ui, "关闭") {
                                                                    self.file_open = None;
                                                                }
                                                            });
                                                            ui.add_space(4.0);
                                                            egui::ScrollArea::vertical()
                                                                .id_source("file_view")
                                                                .max_height(400.0)
                                                                .min_scrolled_height(320.0)
                                                                .auto_shrink([false, false])
                                                                .show(ui, |ui| {
                                                                    ui.add(
                                                                        egui::Label::new(
                                                                            egui::RichText::new(&body)
                                                                                .size(11.5)
                                                                                .color(C_TXT)
                                                                                .monospace(),
                                                                        )
                                                                        .wrap()
                                                                        .selectable(true),
                                                                    );
                                                                });
                                                        }
                                                    } else {
                                                        if self.tree.is_empty() {
                                                            ui.label(
                                                                egui::RichText::new(
                                                                    "正在列目录…",
                                                                )
                                                                .size(12.0)
                                                                .color(C_DIM),
                                                            );
                                                        }
                                                        let tree = self.tree.clone();
                                                        for e in &tree {
                                                            let color =
                                                                if e.is_dir { C_ACCENT } else { C_TXT };
                                                            let label = if e.is_dir {
                                                                format!("> {}/", e.name)
                                                            } else {
                                                                format!(
                                                                    "  {}   {:.1} KB",
                                                                    e.name,
                                                                    e.size as f64 / 1024.0
                                                                )
                                                            };
                                                            let r = ui.add(
                                                                egui::Label::new(
                                                                    egui::RichText::new(label)
                                                                        .size(12.0)
                                                                        .color(color),
                                                                )
                                                                .selectable(false)
                                                                .sense(egui::Sense::click()),
                                                            );
                                                            if r.clicked() {
                                                                if e.is_dir {
                                                                    want_dir =
                                                                        Some(e.path.clone());
                                                                } else {
                                                                    want_file =
                                                                        Some(e.path.clone());
                                                                }
                                                            }
                                                            if r.hovered() {
                                                                ui.ctx().set_cursor_icon(
                                                                    egui::CursorIcon::PointingHand,
                                                                );
                                                            }
                                                        }
                                                    }
                                                }
                                            });
                                        } else if self.detail_err.is_none() {
                                            ui.label(
                                                egui::RichText::new("正在加载项目…")
                                                    .size(12.5)
                                                    .color(C_DIM),
                                            );
                                        }
                                    }

                                    View::Upload => {
                                        ui.horizontal(|ui| {
                                            if small_button(ui, "← 返回") {
                                                self.view = View::Home;
                                            }
                                            ui.label(
                                                egui::RichText::new("把本地项目推到 GitHub")
                                                    .size(13.0)
                                                    .strong()
                                                    .color(C_TXT),
                                            );
                                        });
                                        ui.add_space(8.0);

                                        // ---- 第一步：授权 ----
                                        card(ui, |ui| {
                                            section_title(ui, "第一步 · 授权");
                                            ui.label(
                                                egui::RichText::new(
                                                    "上传需要写权限。当前网络下 HTTPS 推送被阻断，只有 SSH 能通——所以用密钥授权，不用账号密码。",
                                                )
                                                .size(11.5)
                                                .color(C_DIM),
                                            );
                                            ui.add_space(8.0);

                                            // 环境状态
                                            ui.horizontal_wrapped(|ui| {
                                                let (txt, col) = match &self.git_ver {
                                                    Some(v) => (format!("git：{}", v), C_OK),
                                                    None => (String::from("git：未检测到（上传需要 git）"), C_BAD),
                                                };
                                                ui.label(egui::RichText::new(txt).size(11.0).color(col));
                                                ui.add_space(10.0);
                                                let (etxt, ecol) = match &self.endpoint {
                                                    Some((h, p)) => (format!("SSH 入口：{}:{}", h, p), C_OK),
                                                    None => (String::from("SSH 入口：暂不可用"), C_BAD),
                                                };
                                                ui.label(egui::RichText::new(etxt).size(11.0).color(ecol));
                                            });
                                            ui.add_space(8.0);

                                            ui.label(
                                                egui::RichText::new("本机公钥（点「复制公钥」，粘到 GitHub 的 SSH keys 页面）")
                                                    .size(11.5)
                                                    .color(C_DIM),
                                            );
                                            ui.add_space(4.0);
                                            let mut pk = self.key_pub.clone();
                                            ui.add(
                                                egui::TextEdit::multiline(&mut pk)
                                                    .desired_width(f32::INFINITY)
                                                    .desired_rows(2)
                                                    .font(egui::TextStyle::Monospace)
                                                    .interactive(false)
                                                    .margin(egui::Margin::symmetric(10.0, 8.0)),
                                            );
                                            ui.add_space(8.0);

                                            ui.horizontal_wrapped(|ui| {
                                                if small_button(ui, "复制公钥") && !self.key_pub.is_empty() {
                                                    action = Some(Action::Copy(self.key_pub.clone()));
                                                }
                                                if small_button(ui, "打开添加页面") {
                                                    action = Some(Action::Open(String::from(
                                                        "https://gh-proxy.com/https://github.com/settings/ssh/new",
                                                    )));
                                                }
                                                if small_button(ui, "重新检测认证") && !self.auth_checking {
                                                    want_auth = true;
                                                }
                                                if small_button(ui, "重新检测入口") {
                                                    want_upinit = true;
                                                }
                                            });

                                            ui.add_space(8.0);
                                            if self.auth_checking {
                                                ui.label(
                                                    egui::RichText::new("正在验证…")
                                                        .size(11.5)
                                                        .color(C_DIM),
                                                );
                                            } else if let Some(a) = &self.auth {
                                                match a {
                                                    Ok(msg) => {
                                                        ui.label(
                                                            egui::RichText::new(format!("✅ 已认证：{}", msg))
                                                                .size(11.5)
                                                                .color(C_OK),
                                                        );
                                                    }
                                                    Err(e) => {
                                                        ui.label(
                                                            egui::RichText::new(format!("⚠ {}", e))
                                                                .size(11.5)
                                                                .color(C_STAR),
                                                        );
                                                        ui.label(
                                                            egui::RichText::new(
                                                                "→ 复制上面的公钥，到 GitHub「Settings → SSH and GPG keys → New SSH key」里粘贴保存，再点「重新检测认证」。只需要做一次。",
                                                            )
                                                            .size(11.0)
                                                            .color(C_DIM),
                                                        );
                                                    }
                                                }
                                            } else {
                                                ui.label(
                                                    egui::RichText::new("点「重新检测认证」看看这个密钥能不能用")
                                                        .size(11.5)
                                                        .color(C_DIM),
                                                );
                                            }
                                        });

                                        ui.add_space(12.0);

                                        // ---- 第二步：选择项目 ----
                                        card(ui, |ui| {
                                            section_title(ui, "第二步 · 选择项目");
                                            ui.label(
                                                egui::RichText::new("本地哪个文件夹要上传？推到哪个仓库？")
                                                    .size(11.5)
                                                    .color(C_DIM),
                                            );
                                            ui.add_space(8.0);

                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    egui::RichText::new("本地目录")
                                                        .size(11.5)
                                                        .color(C_TXT),
                                                );
                                                let w = (ui.available_width() - 90.0).max(160.0);
                                                ui.add_sized(
                                                    [w, 28.0],
                                                    egui::TextEdit::singleline(&mut self.up_dir)
                                                        .hint_text("例如 D:\\my-project")
                                                        .font(egui::TextStyle::Monospace)
                                                        .margin(egui::Margin::symmetric(8.0, 5.0)),
                                                );
                                                if small_button(ui, "浏览…") {
                                                    want_pick = true;
                                                }
                                            });
                                            if !self.up_dir.trim().is_empty() {
                                                let (n, size) =
                                                    crate::upload::count_files(self.up_dir.trim());
                                                ui.label(
                                                    egui::RichText::new(format!(
                                                        "  {} 个文件，约 {:.1} MB",
                                                        n,
                                                        size as f64 / 1048576.0
                                                    ))
                                                    .size(10.5)
                                                    .color(C_DIM),
                                                );
                                            }

                                            ui.add_space(8.0);
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    egui::RichText::new("目标仓库")
                                                        .size(11.5)
                                                        .color(C_TXT),
                                                );
                                                let w = (ui.available_width() - 210.0).max(150.0);
                                                ui.add_sized(
                                                    [w, 28.0],
                                                    egui::TextEdit::singleline(&mut self.up_repo)
                                                        .hint_text("owner/repo，这个仓库要已在 GitHub 上存在")
                                                        .font(egui::TextStyle::Monospace)
                                                        .margin(egui::Margin::symmetric(8.0, 5.0)),
                                                );
                                                ui.label(
                                                    egui::RichText::new("分支").size(11.5).color(C_TXT),
                                                );
                                                ui.add_sized(
                                                    [80.0, 28.0],
                                                    egui::TextEdit::singleline(&mut self.up_branch)
                                                        .margin(egui::Margin::symmetric(8.0, 5.0)),
                                                );
                                            });

                                            ui.add_space(8.0);
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    egui::RichText::new("提交说明")
                                                        .size(11.5)
                                                        .color(C_TXT),
                                                );
                                                let w = (ui.available_width() - 80.0).max(160.0);
                                                ui.add_sized(
                                                    [w, 28.0],
                                                    egui::TextEdit::singleline(&mut self.up_msg)
                                                        .margin(egui::Margin::symmetric(8.0, 5.0)),
                                                );
                                            });

                                            ui.add_space(10.0);
                                            ui.horizontal(|ui| {
                                                let can = !self.up_running;
                                                let btn = egui::Button::new(
                                                    egui::RichText::new(if self.up_running {
                                                        "正在上传…"
                                                    } else {
                                                        "开始上传"
                                                    })
                                                    .size(13.0)
                                                    .color(egui::Color32::WHITE),
                                                )
                                                .fill(if can { C_OK } else { egui::Color32::from_rgb(60, 70, 80) })
                                                .rounding(egui::Rounding::same(6.0))
                                                .min_size(egui::vec2(110.0, 32.0));
                                                if ui.add_enabled(can, btn).clicked() {
                                                    want_push = true;
                                                }
                                                if small_button(ui, "清空日志") {
                                                    self.up_log.clear();
                                                    self.up_ok = None;
                                                }
                                            });

                                            ui.add_space(6.0);
                                            ui.label(
                                                egui::RichText::new(
                                                    "说明：会上传该目录下除 .git 以外的全部文件；已有改动会自动提交。仓库不存在或密钥没写权限时会明确报错。",
                                                )
                                                .size(10.5)
                                                .color(C_DIM),
                                            );
                                        });

                                        ui.add_space(12.0);

                                        // ---- 进度 ----
                                        if !self.up_log.is_empty() || self.up_running {
                                            card(ui, |ui| {
                                                section_title(ui, "进度");
                                                if let Some(ok) = self.up_ok {
                                                    ui.label(
                                                        egui::RichText::new(if ok {
                                                            "✅ 上传成功"
                                                        } else {
                                                            "❌ 上传失败"
                                                        })
                                                        .size(12.5)
                                                        .strong()
                                                        .color(if ok { C_OK } else { C_BAD }),
                                                    );
                                                }
                                                ui.add_space(6.0);
                                                let text = self.up_log.join("\n");
                                                egui::ScrollArea::vertical()
                                                    .id_source("up_log")
                                                    .max_height(260.0)
                                                    .min_scrolled_height(120.0)
                                                    .auto_shrink([false, false])
                                                    .stick_to_bottom(true)
                                                    .show(ui, |ui| {
                                                        ui.add(
                                                            egui::Label::new(
                                                                egui::RichText::new(&text)
                                                                    .size(11.0)
                                                                    .monospace()
                                                                    .color(C_TXT),
                                                            )
                                                            .wrap()
                                                            .selectable(true),
                                                        );
                                                    });
                                            });
                                        }
                                    }
                                }

                                ui.add_space(24.0);
                            });
                        });
                    });
            });

        // ---- 处理动作 ----
        if let Some(a) = action {
            match a {
                Action::Copy(t) => {
                    ctx.copy_text(t);
                    self.toast("已复制到剪贴板", now);
                }
                Action::Open(u) => {
                    open_url(&u);
                    self.toast("已在浏览器打开", now);
                }
            }
        }
        if recheck {
            self.start_probe(ctx.clone());
        }
        if want_search {
            self.start_search(ctx);
        }
        if let Some(p) = want_page {
            self.goto_page(ctx, p);
        }
        if let Some(f) = want_repo {
            self.open_repo(ctx, &f);
        }
        if let Some(d) = want_dir {
            self.enter_dir(ctx, &d);
        }
        if let Some(f) = want_file {
            self.open_file(ctx, &f);
        }
        if want_auth {
            self.upload_check_auth(ctx);
        }
        if want_upinit {
            self.upload_init(ctx);
        }
        if want_pick {
            if let Some(p) = crate::ssh::pick_folder() {
                self.up_dir = p;
            }
        }
        if want_push {
            self.upload_push(ctx);
        }
        if want_upload {
            self.view = View::Upload;
            if self.key_pub.is_empty() {
                self.upload_init(ctx);
            }
        }

        // ---- 自截图（调试开关）----
        if let Some(path) = self.shot_path.clone() {
            if !self.shot_done && now >= self.shot_at {
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot);
                self.shot_done = true;
            }
            if self.shot_done {
                let img = ctx.input(|i| {
                    i.events.iter().find_map(|e| match e {
                        egui::Event::Screenshot { image, .. } => Some(image.clone()),
                        _ => None,
                    })
                });
                if let Some(img) = img {
                    let _ = save_bmp(&path, &img);
                    std::process::exit(0);
                }
                ctx.request_repaint();
            }
        }

        // ---- 提示条 ----
        if let Some((msg, t0)) = self.toast.clone() {
            let age = now - t0;
            if age < 2.0 {
                egui::TopBottomPanel::bottom("toast")
                    .frame(
                        egui::Frame::none()
                            .fill(C_OK)
                            .inner_margin(egui::Margin::symmetric(12.0, 6.0)),
                    )
                    .show(ctx, |ui| {
                        ui.centered_and_justified(|ui| {
                            ui.label(
                                egui::RichText::new(&msg).size(12.0).color(egui::Color32::WHITE),
                            );
                        });
                    });
                ctx.request_repaint_after(std::time::Duration::from_millis(120));
            } else {
                self.toast = None;
            }
        }
    }
}

/// 12345 -> 12.3k
fn fmt_num(n: u64) -> String {
    if n >= 10_000 {
        format!("{:.1}k", n as f64 / 1000.0)
    } else {
        n.to_string()
    }
}

/// README 的轻量清洗：去掉 markdown 标记，让纯文本读起来像文章
pub(crate) fn clean_md(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_code = false;
    for line in s.lines() {
        let t = line.trim_end();
        let ts = t.trim_start();
        if ts.starts_with("```") {
            in_code = !in_code;
            continue;
        }
        if in_code {
            out.push_str("    ");
            out.push_str(t);
            out.push('\n');
            continue;
        }
        if ts.starts_with('#') {
            let head = ts.trim_start_matches('#').trim();
            if !head.is_empty() {
                out.push_str(head);
                out.push('\n');
            }
            continue;
        }
        // 图片 ![alt](url) 直接整段丢掉
        if ts.starts_with("![") {
            continue;
        }
        let mut l = t.replace("**", "").replace("__", "").replace('`', "");
        l = l.replace("<br>", "").replace("<br/>", "").replace("<br />", "");
        // [文字](链接) -> 文字（链接），只处理单层
        while let (Some(a), Some(b)) = (l.find('['), l.find(']')) {
            if b < a {
                break;
            }
            let after = &l[b + 1..];
            if !after.starts_with('(') {
                break;
            }
            let close = match after.find(')') {
                Some(c) => c,
                None => break,
            };
            let text = l[a + 1..b].to_string();
            let url = after[1..close].to_string();
            let new = if url.starts_with("http") && url != text {
                format!("{} ({})", text, url)
            } else {
                text
            };
            l = format!("{}{}{}", &l[..a], new, &after[close + 1..]);
            if l.len() > 4_000_000 {
                break;
            }
        }
        // 水平线
        let stripped: String = ts.chars().filter(|c| *c != '-').collect();
        if ts.len() > 2 && stripped.trim().is_empty() {
            out.push_str("────────\n");
            continue;
        }
        out.push_str(&l);
        out.push('\n');
    }
    // 压缩连续空行
    let mut res = String::with_capacity(out.len());
    let mut blank = 0;
    for line in out.lines() {
        if line.trim().is_empty() {
            blank += 1;
            if blank > 1 {
                continue;
            }
        } else {
            blank = 0;
        }
        res.push_str(line);
        res.push('\n');
    }
    res
}

fn setup_look(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    // 字体查找顺序：程序自带（便携包）→ 系统字体。
    // 自带字体放在 exe 同目录的 fonts\ 下，保证换台电脑也能显示中文。
    let mut candidates: Vec<std::path::PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("fonts").join("simhei.ttf"));
            candidates.push(dir.join("simhei.ttf"));
        }
    }
    for name in ["simhei.ttf", "Deng.ttf", "simkai.ttf", "simfang.ttf"] {
        candidates.push(std::path::PathBuf::from(r"C:\Windows\Fonts").join(name));
    }
    for p in &candidates {
        if let Ok(bytes) = std::fs::read(p) {
            fonts
                .font_data
                .insert("cjk".to_owned(), egui::FontData::from_owned(bytes));
            if let Some(f) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
                f.insert(0, "cjk".to_owned());
            }
            if let Some(f) = fonts.families.get_mut(&egui::FontFamily::Monospace) {
                f.push("cjk".to_owned());
            }
            break;
        }
    }
    ctx.set_fonts(fonts);

    let mut v = egui::Visuals::dark();
    v.panel_fill = C_BG;
    v.window_fill = C_CARD;
    v.extreme_bg_color = egui::Color32::from_rgb(12, 18, 26);
    v.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0_f32, C_LINE);
    v.widgets.inactive.bg_fill = egui::Color32::from_rgb(26, 37, 51);
    v.widgets.inactive.weak_bg_fill = egui::Color32::from_rgb(26, 37, 51);
    v.widgets.hovered.bg_fill = egui::Color32::from_rgb(34, 48, 63);
    v.widgets.hovered.weak_bg_fill = egui::Color32::from_rgb(34, 48, 63);
    v.widgets.active.bg_fill = egui::Color32::from_rgb(31, 111, 235);
    ctx.set_visuals(v);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.button_padding = egui::vec2(10.0, 4.0);
    ctx.set_style(style);
}

fn card<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let w = ui.available_width();
    egui::Frame::none()
        .fill(C_CARD)
        .stroke(egui::Stroke::new(1.0_f32, C_LINE))
        .rounding(egui::Rounding::same(10.0))
        .inner_margin(egui::Margin::symmetric(16.0, 14.0))
        .show(ui, |ui| {
            ui.set_min_width((w - 34.0).max(240.0));
            add(ui)
        })
        .inner
}

fn section_title(ui: &mut egui::Ui, text: &str) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(3.0, 14.0), egui::Sense::hover());
        ui.painter()
            .rect_filled(rect, egui::Rounding::same(2.0), C_ACCENT);
        ui.label(egui::RichText::new(text).size(14.0).strong().color(C_TXT));
    });
    ui.add_space(6.0);
}

fn dot(ui: &mut egui::Ui, ok: bool) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(10.0, 14.0), egui::Sense::hover());
    ui.painter()
        .circle_filled(rect.center(), 4.0, if ok { C_OK } else { C_BAD });
}

fn badge(ui: &mut egui::Ui, text: &'static str, kind: RowKind) {
    let (bg, fg) = match kind {
        RowKind::Web => (
            egui::Color32::from_rgb(19, 46, 27),
            egui::Color32::from_rgb(86, 211, 100),
        ),
        RowKind::Download => (
            egui::Color32::from_rgb(43, 33, 19),
            egui::Color32::from_rgb(227, 179, 65),
        ),
        RowKind::Command => (
            egui::Color32::from_rgb(19, 31, 51),
            egui::Color32::from_rgb(121, 192, 255),
        ),
    };
    egui::Frame::none()
        .fill(bg)
        .stroke(egui::Stroke::new(1.0_f32, fg.gamma_multiply(0.35)))
        .rounding(egui::Rounding::same(20.0))
        .inner_margin(egui::Margin::symmetric(9.0, 2.0))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(text).size(10.5).color(fg));
        });
}

fn small_button(ui: &mut egui::Ui, text: &str) -> bool {
    ui.add(
        egui::Button::new(egui::RichText::new(text).size(11.5))
            .fill(egui::Color32::from_rgb(26, 37, 51))
            .rounding(egui::Rounding::same(6.0))
            .min_size(egui::vec2(52.0, 22.0)),
    )
    .clicked()
}

fn open_url(u: &str) {
    let _ = std::process::Command::new("cmd")
        .args(["/c", "start", "", u])
        .spawn();
}

/// 把 egui 截到的画面写成 24/32 位 BMP（无需引入图像编码库）
fn save_bmp(path: &str, img: &egui::ColorImage) -> std::io::Result<()> {
    let w = img.width();
    let h = img.height();
    let data_size = (w * h * 4) as u32;
    let file_size = 54 + data_size;
    let mut buf: Vec<u8> = Vec::with_capacity(file_size as usize);
    buf.extend_from_slice(b"BM");
    buf.extend_from_slice(&file_size.to_le_bytes());
    buf.extend_from_slice(&0u16.to_le_bytes());
    buf.extend_from_slice(&0u16.to_le_bytes());
    buf.extend_from_slice(&54u32.to_le_bytes());
    buf.extend_from_slice(&40u32.to_le_bytes());
    buf.extend_from_slice(&(w as i32).to_le_bytes());
    buf.extend_from_slice(&(h as i32).to_le_bytes());
    buf.extend_from_slice(&1u16.to_le_bytes());
    buf.extend_from_slice(&32u16.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());
    buf.extend_from_slice(&data_size.to_le_bytes());
    buf.extend_from_slice(&2835i32.to_le_bytes());
    buf.extend_from_slice(&2835i32.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());
    for y in (0..h).rev() {
        for x in 0..w {
            let c = img.pixels[y * w + x];
            buf.push(c.b());
            buf.push(c.g());
            buf.push(c.r());
            buf.push(255);
        }
    }
    std::fs::write(path, buf)
}
