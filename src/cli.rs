//! 命令行接口（CLI）
//!
//! 设计目标：所有能力都能被脚本调用。
//! - 数据走 stdout，错误走 stderr，两者不混
//! - `--json` 时 stdout 只输出一个 JSON 对象，方便 jq / Python 解析
//! - 退出码固定：0 成功 / 1 参数错误 / 2 运行失败 / 3 未找到
//! - 兼容旧的 `--search` `--probe` `--push` 等写法

use crate::{channels, gh, links, ssh, ui, upload};
use serde_json::{json, Value};

pub const E_OK: i32 = 0;
pub const E_USAGE: i32 = 1;
pub const E_FAIL: i32 = 2;
pub const E_NOTFOUND: i32 = 3;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub enum Outcome {
    Exit(i32),
    Gui(ui::Config),
}

// ---------------------------------------------------------------- 参数解析

pub struct Args {
    pub cmd: String,
    pub pos: Vec<String>,
    pub flags: Vec<String>,
    pub opts: Vec<(String, String)>,
}

/// 不需要取值的开关
const BOOL_FLAGS: &[&str] = &[
    "json", "plain", "help", "version", "all", "quiet", "raw",
];

impl Args {
    pub fn has(&self, n: &str) -> bool {
        self.flags.iter().any(|f| f == n)
    }
    pub fn opt(&self, n: &str) -> Option<String> {
        self.opts.iter().find(|(k, _)| k == n).map(|(_, v)| v.clone())
    }
    pub fn is_json(&self) -> bool {
        self.has("json")
    }
    pub fn limit(&self, default: usize) -> usize {
        self.opt("limit")
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(default)
    }
}

fn parse_args(raw: &[String]) -> Args {
    let mut cmd = String::new();
    let mut pos: Vec<String> = Vec::new();
    let mut flags: Vec<String> = Vec::new();
    let mut opts: Vec<(String, String)> = Vec::new();

    let mut i = 0;
    while i < raw.len() {
        let a = &raw[i];
        if a == "-h" {
            flags.push("help".into());
            i += 1;
            continue;
        }
        if a == "-V" {
            flags.push("version".into());
            i += 1;
            continue;
        }
        if let Some(name) = a.strip_prefix("--") {
            if name.is_empty() {
                i += 1;
                continue;
            }
            if let Some((k, v)) = name.split_once('=') {
                opts.push((k.to_string(), v.to_string()));
                i += 1;
                continue;
            }
            if !BOOL_FLAGS.contains(&name) {
                if let Some(next) = raw.get(i + 1) {
                    if !next.starts_with('-') {
                        opts.push((name.to_string(), next.clone()));
                        i += 2;
                        continue;
                    }
                }
            }
            flags.push(name.to_string());
            i += 1;
            continue;
        }
        if cmd.is_empty() {
            cmd = a.clone();
        } else {
            pos.push(a.clone());
        }
        i += 1;
    }
    Args { cmd, pos, flags, opts }
}

// ---------------------------------------------------------------- 输出工具

fn out_json(v: &Value) {
    match serde_json::to_string(v) {
        Ok(s) => println!("{}", s),
        Err(_) => println!("{{\"ok\":false,\"error\":\"JSON 序列化失败\"}}"),
    }
}

fn ok_json(data: Value) {
    out_json(&json!({ "ok": true, "data": data }));
}

fn fail(msg: &str, json_mode: bool, code: i32) -> i32 {
    if json_mode {
        out_json(&json!({ "ok": false, "error": msg }));
    } else {
        eprintln!("错误：{}", msg);
    }
    code
}

/// 根据错误文本判定退出码
fn exit_for(e: &str) -> i32 {
    let low = e.to_lowercase();
    if low.contains("not found")
        || e.contains("没有找到")
        || e.contains("没有取到")
        || e.contains("不存在")
        || e.contains("不是文本内容")
    {
        E_NOTFOUND
    } else {
        E_FAIL
    }
}

/// 千分位
fn commas(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn kb(n: u64) -> String {
    if n < 1024 {
        format!("{} B", n)
    } else if n < 1024 * 1024 {
        format!("{:.1} KB", n as f64 / 1024.0)
    } else {
        format!("{:.1} MB", n as f64 / 1048576.0)
    }
}

fn kind_name(k: links::RowKind) -> &'static str {
    match k {
        links::RowKind::Web => "web",
        links::RowKind::Download => "download",
        links::RowKind::Command => "command",
    }
}

/// 终端显示宽度（中日韩字符按 2 列算）
fn disp_w(s: &str) -> usize {
    s.chars()
        .map(|c| {
            let u = c as u32;
            if (0x1100..=0x115F).contains(&u)
                || (0x2E80..=0xA4CF).contains(&u)
                || (0xAC00..=0xD7A3).contains(&u)
                || (0xF900..=0xFAFF).contains(&u)
                || (0xFE30..=0xFE6F).contains(&u)
                || (0xFF00..=0xFF60).contains(&u)
                || (0xFFE0..=0xFFE6).contains(&u)
            {
                2
            } else {
                1
            }
        })
        .sum()
}

fn pad(s: &str, w: usize) -> String {
    let n = disp_w(s);
    let mut r = String::from(s);
    for _ in n..w {
        r.push(' ');
    }
    r
}

macro_rules! ok_or {
    ($expr:expr, $json:expr) => {
        match $expr {
            Ok(v) => v,
            Err(e) => return Outcome::Exit(fail(&e, $json, exit_for(&e))),
        }
    };
}

// ---------------------------------------------------------------- 入口

pub fn run(raw: &[String]) -> Outcome {
    // 无参数 → 图形界面
    if raw.is_empty() {
        return Outcome::Gui(ui::Config::default());
    }

    // 兼容旧式单参数写法
    if raw[0].starts_with('-') {
        return run_legacy(raw);
    }

    let args = parse_args(raw);

    if args.has("help") {
        return Outcome::Exit(help_for(&args.cmd));
    }
    if args.has("version") {
        println!("connect-github {}", VERSION);
        return Outcome::Exit(E_OK);
    }

    match args.cmd.as_str() {
        "search" | "s" => cmd_search(&args),
        "repo" | "r" => cmd_repo(&args),
        "readme" => cmd_readme(&args),
        "ls" | "list" => cmd_ls(&args),
        "cat" => cmd_cat(&args),
        "links" | "link" => cmd_links(&args),
        "probe" => cmd_probe(&args),
        "ssh" => cmd_ssh(&args),
        "push" | "upload" => cmd_push(&args),
        "selftest" => cmd_selftest(&args),
        "gui" => Outcome::Gui(ui::Config::default()),
        "help" => Outcome::Exit(help_for(args.pos.first().map(|s| s.as_str()).unwrap_or(""))),
        "version" => {
            println!("connect-github {}", VERSION);
            Outcome::Exit(E_OK)
        }
        other => {
            eprintln!("未知命令：{}", other);
            eprintln!("运行 `connect-github help` 查看全部命令。");
            Outcome::Exit(E_USAGE)
        }
    }
}

/// 兼容 `--search 关键词` / `--probe` / `--push dir repo` 等旧写法
fn run_legacy(raw: &[String]) -> Outcome {
    let a = raw[0].as_str();
    let json_mode = raw.iter().any(|x| x == "--json");
    let rest: Vec<String> = raw[1..].to_vec();

    match a {
        "--help" | "-h" => Outcome::Exit(help_for("")),
        "--version" | "-V" => {
            println!("connect-github {}", VERSION);
            Outcome::Exit(E_OK)
        }
        "--probe" => {
            let mut v = vec!["probe".to_string()];
            if json_mode {
                v.push("--json".into());
            }
            cmd_probe(&parse_args(&v))
        }
        "--selftest" => {
            let mut v = vec!["selftest".to_string()];
            if json_mode {
                v.push("--json".into());
            }
            cmd_selftest(&parse_args(&v))
        }
        "--search" => {
            let q = rest.first().cloned().unwrap_or_default();
            let mut v = vec!["search".to_string(), q];
            if json_mode {
                v.push("--json".into());
            }
            cmd_search(&parse_args(&v))
        }
        "--ssh-test" => {
            let mut v = vec!["ssh".to_string()];
            if json_mode {
                v.push("--json".into());
            }
            cmd_ssh(&parse_args(&v))
        }
        "--push" => {
            let dir = rest.first().cloned().unwrap_or_default();
            let full = rest.get(1).cloned().unwrap_or_default();
            let br = rest.get(2).cloned().unwrap_or_else(|| "main".into());
            let mut v = vec!["push".to_string(), dir, full, br];
            if json_mode {
                v.push("--json".into());
            }
            cmd_push(&parse_args(&v))
        }
        "--shot" => {
            // 调试用：截图
            let mut cfg = ui::Config::default();
            let path = rest.first().cloned().unwrap_or_default();
            if path.is_empty() {
                return Outcome::Exit(E_USAGE);
            }
            let mut delay = 4.0_f64;
            if let Some(i) = rest.iter().position(|x| x == "--shot-delay") {
                if let Some(d) = rest.get(i + 1).and_then(|s| s.parse::<f64>().ok()) {
                    delay = d;
                }
            }
            cfg.shot = Some((path, delay));
            cfg.shot_bottom = rest.iter().any(|x| x == "--shot-bottom");
            Outcome::Gui(cfg)
        }
        _ if a.starts_with("--gui") => {
            let mut cfg = ui::Config::default();
            match a {
                "--gui-upload" => cfg.init = Some(ui::Init::Upload),
                "--gui" => {
                    if let Some(q) = rest.iter().find(|x| !x.starts_with('-')) {
                        cfg.init = Some(ui::Init::Query(q.clone()));
                    }
                }
                "--gui-repo" => {
                    if let Some(f) = rest.iter().find(|x| !x.starts_with('-')) {
                        cfg.init = Some(ui::Init::Repo(f.clone()));
                    }
                }
                "--gui-files" => {
                    if let Some(f) = rest.iter().find(|x| !x.starts_with('-')) {
                        cfg.init = Some(ui::Init::Files(f.clone()));
                    }
                }
                _ => {}
            }
            Outcome::Gui(cfg)
        }
        _ => {
            eprintln!("未知参数：{}", a);
            eprintln!("运行 `connect-github help` 查看用法。");
            Outcome::Exit(E_USAGE)
        }
    }
}

// ---------------------------------------------------------------- 各命令

fn cmd_search(args: &Args) -> Outcome {
    let j = args.is_json();
    let q = args.pos.join(" ");
    if q.trim().is_empty() {
        return Outcome::Exit(fail("用法：connect-github search <关键词> [--sort best|stars|updated] [--page N] [--limit N]", j, E_USAGE));
    }
    let sort = match args.opt("sort").unwrap_or_default().as_str() {
        "stars" | "star" => "stars",
        "updated" | "update" => "updated",
        _ => "",
    };
    let page: u32 = args
        .opt("page")
        .and_then(|s| s.parse().ok())
        .unwrap_or(1)
        .max(1);
    let limit = args.limit(gh::PER_PAGE as usize);

    let p = ok_or!(gh::search(&q, sort, page), j);
    let items: Vec<&gh::Item> = p.items.iter().take(limit).collect();

    if j {
        let arr: Vec<Value> = items
            .iter()
            .map(|it| {
                json!({
                    "full_name": it.full_name,
                    "description": it.desc,
                    "stars": it.stars,
                    "forks": it.forks,
                    "language": it.lang,
                    "updated": if it.updated.len() >= 10 { &it.updated[..10] } else { it.updated.as_str() },
                    "url": it.url,
                    "archived": it.archived,
                    "topics": it.topics,
                })
            })
            .collect();
        ok_json(json!({
            "query": q,
            "sort": if sort.is_empty() { "best" } else { sort },
            "page": page,
            "total": p.total,
            "count": arr.len(),
            "items": arr,
        }));
        return Outcome::Exit(E_OK);
    }

    let total_pages = (p.total + gh::PER_PAGE as u64 - 1) / gh::PER_PAGE as u64;
    println!(
        "「{}」共 {} 个仓库，第 {}/{} 页",
        q,
        commas(p.total),
        page,
        total_pages.max(1)
    );
    if items.is_empty() {
        println!("（没有结果）");
    }
    for (i, it) in items.iter().enumerate() {
        let n = (page as usize - 1) * gh::PER_PAGE as usize + i + 1;
        println!();
        println!("{}. {}", n, it.full_name);
        println!(
            "   ★ {}   {}   {}",
            commas(it.stars),
            if it.lang.is_empty() { "-" } else { it.lang.as_str() },
            if it.updated.len() >= 10 {
                format!("更新 {}", &it.updated[..10])
            } else {
                String::new()
            }
        );
        if !it.desc.is_empty() {
            println!("   {}", it.desc);
        }
        if !it.url.is_empty() {
            println!("   {}", it.url);
        }
    }
    Outcome::Exit(E_OK)
}

fn cmd_repo(args: &Args) -> Outcome {
    let j = args.is_json();
    let full = match args.pos.first() {
        Some(f) if !f.trim().is_empty() => f.trim().to_string(),
        _ => {
            return Outcome::Exit(fail(
                "用法：connect-github repo <owner/repo> [--json]",
                j,
                E_USAGE,
            ))
        }
    };
    let d = ok_or!(gh::repo(&full), j);

    if j {
        ok_json(json!({
            "full_name": d.full_name,
            "description": d.desc,
            "stars": d.stars,
            "forks": d.forks,
            "open_issues": d.issues,
            "language": d.lang,
            "license": d.license,
            "pushed_at": d.updated,
            "default_branch": d.branch,
            "size_kb": d.size_kb,
            "archived": d.archived,
            "homepage": d.homepage,
            "topics": d.topics,
            "html_url": format!("https://github.com/{}", d.full_name),
            "mirror_url": gh::mirror_url(&d.full_name),
            "zip_url": gh::zip_url(&d.full_name, &d.branch),
        }));
        return Outcome::Exit(E_OK);
    }

    println!("{}", d.full_name);
    if !d.desc.is_empty() {
        println!("{}", d.desc);
    }
    println!("★ {}   Fork {}   Issue {}", commas(d.stars), commas(d.forks), commas(d.issues));
    println!(
        "语言 {}   许可证 {}   体积 {}   默认分支 {}   更新 {}",
        if d.lang.is_empty() { "-" } else { d.lang.as_str() },
        if d.license.is_empty() { "-" } else { d.license.as_str() },
        kb(d.size_kb * 1024),
        d.branch,
        d.updated
    );
    if d.archived {
        println!("状态 已归档（只读）");
    }
    if !d.homepage.is_empty() {
        println!("主页 {}", d.homepage);
    }
    if !d.topics.is_empty() {
        println!("标签 {}", d.topics.join(", "));
    }
    println!("网页 https://github.com/{}", d.full_name);
    println!("镜像 {}", gh::mirror_url(&d.full_name));
    println!("下载 {}", gh::zip_url(&d.full_name, &d.branch));
    Outcome::Exit(E_OK)
}

fn cmd_readme(args: &Args) -> Outcome {
    let j = args.is_json();
    let full = match args.pos.first() {
        Some(f) if !f.trim().is_empty() => f.trim().to_string(),
        _ => {
            return Outcome::Exit(fail(
                "用法：connect-github readme <owner/repo> [--plain] [--json]",
                j,
                E_USAGE,
            ))
        }
    };
    let text = ok_or!(gh::readme(&full), j);
    let body = if args.has("plain") {
        ui::clean_md(&text)
    } else {
        text
    };

    if j {
        ok_json(json!({
            "repo": full,
            "chars": body.chars().count(),
            "plain": args.has("plain"),
            "readme": body,
        }));
        return Outcome::Exit(E_OK);
    }
    println!("{}", body);
    Outcome::Exit(E_OK)
}

/// ls / cat 共用的分支解析
fn resolve_branch(full: &str, args: &Args) -> Result<String, String> {
    if let Some(b) = args.opt("branch") {
        return Ok(b);
    }
    match gh::repo(full) {
        Ok(d) if !d.branch.is_empty() => Ok(d.branch),
        _ => Ok("HEAD".to_string()),
    }
}

fn cmd_ls(args: &Args) -> Outcome {
    let j = args.is_json();
    let full = match args.pos.first() {
        Some(f) if !f.trim().is_empty() => f.trim().to_string(),
        _ => {
            return Outcome::Exit(fail(
                "用法：connect-github ls <owner/repo> [路径] [--branch B] [--json]",
                j,
                E_USAGE,
            ))
        }
    };
    let path = args.pos.get(1).cloned().unwrap_or_default();
    let branch = match resolve_branch(&full, args) {
        Ok(b) => b,
        Err(e) => return Outcome::Exit(fail(&e, j, E_FAIL)),
    };
    let entries = ok_or!(gh::tree(&full, &path, &branch), j);

    if j {
        let arr: Vec<Value> = entries
            .iter()
            .map(|e| {
                json!({
                    "name": e.name,
                    "path": e.path,
                    "type": if e.is_dir { "dir" } else { "file" },
                    "size": if e.is_dir { 0 } else { e.size },
                })
            })
            .collect();
        ok_json(json!({
            "repo": full,
            "path": if path.is_empty() { "/" } else { path.as_str() },
            "branch": branch,
            "count": arr.len(),
            "entries": arr,
        }));
        return Outcome::Exit(E_OK);
    }

    println!("/{}  (分支 {})", path, branch);
    if entries.is_empty() {
        println!("（空目录）");
    }
    for e in &entries {
        if e.is_dir {
            println!("  {}/", e.name);
        } else {
            println!("  {:<44} {}", e.name, kb(e.size));
        }
    }
    Outcome::Exit(E_OK)
}

fn cmd_cat(args: &Args) -> Outcome {
    let j = args.is_json();
    if args.pos.len() < 2 {
        return Outcome::Exit(fail(
            "用法：connect-github cat <owner/repo> <文件路径> [--branch B] [--json]",
            j,
            E_USAGE,
        ));
    }
    let full = args.pos[0].trim().to_string();
    let path = args.pos[1].clone();
    let branch = match resolve_branch(&full, args) {
        Ok(b) => b,
        Err(e) => return Outcome::Exit(fail(&e, j, E_FAIL)),
    };
    let text = ok_or!(gh::file(&full, &path, &branch), j);

    if j {
        let binary = text.contains('\u{0}');
        ok_json(json!({
            "repo": full,
            "path": path,
            "branch": branch,
            "lines": text.lines().count(),
            "chars": text.chars().count(),
            "binary": binary,
            "content": text,
        }));
        return Outcome::Exit(E_OK);
    }
    print!("{}", text);
    if !text.ends_with('\n') {
        println!();
    }
    Outcome::Exit(E_OK)
}

fn cmd_links(args: &Args) -> Outcome {
    let j = args.is_json();
    let raw = args.pos.join(" ");
    if raw.trim().is_empty() {
        return Outcome::Exit(fail(
            "用法：connect-github links <GitHub链接 | owner/repo> [--json]",
            j,
            E_USAGE,
        ));
    }
    let p = match links::parse(&raw) {
        Some(p) => p,
        None => {
            return Outcome::Exit(fail(
                "看不懂这个链接（支持仓库主页 / blob / tree / raw / releases / archive / git@ / owner/repo）",
                j,
                E_NOTFOUND,
            ))
        }
    };
    let rows = links::rows(&p);

    if j {
        let arr: Vec<Value> = rows
            .iter()
            .map(|r| {
                json!({
                    "tag": r.tag,
                    "kind": kind_name(r.kind),
                    "value": r.text,
                    "note": r.note,
                })
            })
            .collect();
        ok_json(json!({
            "input": raw,
            "owner": p.owner,
            "repo": p.repo,
            "type": p.kind.label(),
            "ref": p.git_ref.clone().unwrap_or_default(),
            "path": p.path.clone().unwrap_or_default(),
            "count": arr.len(),
            "links": arr,
        }));
        return Outcome::Exit(E_OK);
    }

    println!("{}  ->  {}/{}  {}", raw, p.owner, p.repo, p.kind.label());
    for r in &rows {
        println!();
        println!("{}", r.tag);
        println!("  {}", r.text);
        if !r.note.is_empty() {
            println!("  {}", r.note);
        }
    }
    Outcome::Exit(E_OK)
}

fn cmd_probe(args: &Args) -> Outcome {
    let j = args.is_json();
    let rs = channels::probe_all();

    if j {
        let arr: Vec<Value> = rs
            .iter()
            .map(|r| json!({ "name": r.name, "ok": r.ok, "ms": r.ms }))
            .collect();
        let alive = rs.iter().filter(|r| r.ok).count();
        ok_json(json!({
            "alive": alive,
            "total": rs.len(),
            "channels": arr,
        }));
        return Outcome::Exit(E_OK);
    }

    println!("{} {}  {}", pad("通道", 26), pad("状态", 8), "耗时");
    for r in &rs {
        println!(
            "{} {}  {} ms",
            pad(&r.name, 26),
            pad(if r.ok { "可用" } else { "不可用" }, 8),
            r.ms
        );
    }
    let alive = rs.iter().filter(|r| r.ok).count();
    println!("可用 {} / {}", alive, rs.len());
    Outcome::Exit(E_OK)
}

fn cmd_ssh(args: &Args) -> Outcome {
    let j = args.is_json();

    let git = ssh::git_available();
    let key = ssh::ensure_key();
    let ep = ssh::pick_endpoint();
    let auth = match &ep {
        Some((h, p)) => Some(ssh::test_auth(h, *p)),
        None => None,
    };

    let auth_ok = matches!(auth, Some(Ok(_)));
    let auth_msg = match &auth {
        Some(Ok(m)) => m.clone(),
        Some(Err(e)) => e.clone(),
        None => "没有可用入口".to_string(),
    };
    let pubkey = key.as_ref().cloned().unwrap_or_default();
    let key_path = ssh::key_path().display().to_string();

    if j {
        let mut v = json!({
            "ok": auth_ok,
            "data": {
                "git": git.clone().unwrap_or_default(),
                "git_found": git.is_some(),
                "key_path": key_path,
                "public_key": pubkey,
                "key_error": key.as_ref().err().cloned().unwrap_or_default(),
                "endpoint": ep.as_ref().map(|(h, p)| format!("{}:{}", h, p)).unwrap_or_default(),
                "endpoint_host": ep.as_ref().map(|(h, _)| h.clone()).unwrap_or_default(),
                "endpoint_port": ep.as_ref().map(|(_, p)| *p).unwrap_or(0),
                "authenticated": auth_ok,
                "auth_message": auth_msg,
            }
        });
        if !auth_ok {
            v["error"] = json!(if auth_msg.is_empty() {
                "认证失败".to_string()
            } else {
                auth_msg.clone()
            });
        }
        out_json(&v);
        return Outcome::Exit(if auth_ok { E_OK } else { E_FAIL });
    }

    println!("git       {}", git.unwrap_or_else(|| "未找到（上传功能需要 git）".into()));
    match &key {
        Ok(pk) => {
            println!("公钥文件  {}", key_path);
            println!("公钥      {}", pk);
        }
        Err(e) => println!("密钥      {}", e),
    }
    match &ep {
        Some((h, p)) => println!("SSH 入口  {}:{}", h, p),
        None => println!("SSH 入口  所有候选 IP 都连不上，当前网络可能临时阻断了 SSH"),
    }
    match &auth {
        Some(Ok(m)) => println!("认证      成功 → {}", m),
        Some(Err(e)) => println!("认证      失败 → {}", e),
        None => println!("认证      跳过（没有入口）"),
    }
    if !auth_ok {
        println!();
        println!("若提示 Permission denied (publickey)，把上面的公钥加到 GitHub：");
        println!("  Settings → SSH and GPG keys → New SSH key");
    }
    Outcome::Exit(if auth_ok { E_OK } else { E_FAIL })
}

fn cmd_push(args: &Args) -> Outcome {
    let j = args.is_json();
    if args.pos.len() < 2 {
        return Outcome::Exit(fail(
            "用法：connect-github push <本地目录> <owner/repo> [分支] [--message 说明] [--json]",
            j,
            E_USAGE,
        ));
    }
    let dir = args.pos[0].clone();
    let full = args.pos[1].clone();
    let branch = args
        .pos
        .get(2)
        .cloned()
        .unwrap_or_else(|| "main".to_string());
    let message = args
        .opt("message")
        .unwrap_or_else(|| format!("update from connect-github {}", VERSION));

    if !std::path::Path::new(&dir).is_dir() {
        return Outcome::Exit(fail(&format!("目录不存在：{}", dir), j, E_USAGE));
    }

    let (nfiles, bytes) = upload::count_files(&dir);

    let ep = match ssh::pick_endpoint() {
        Some(e) => e,
        None => {
            return Outcome::Exit(fail(
                "找不到可用 SSH 入口（所有候选 IP 都连不上）",
                j,
                E_FAIL,
            ))
        }
    };
    let key = ssh::key_path();
    let cmd_line = ssh::git_ssh_command(&key, &ep.0, ep.1);

    let r = upload::push_folder(
        &dir,
        &full,
        &branch,
        &message,
        &ep.0,
        ep.1,
        &cmd_line,
        &mut |m| {
            if !j {
                println!("{}", m);
            }
        },
    );

    if j {
        let mut v = json!({
            "ok": r.ok,
            "data": {
                "ok": r.ok,
                "dir": dir,
                "repo": full,
                "branch": branch,
                "message": message,
                "files": nfiles,
                "bytes": bytes,
                "endpoint": format!("{}:{}", ep.0, ep.1),
                "log": r.log,
            }
        });
        if !r.ok {
            v["error"] = json!("推送失败，具体原因见 data.log 最后几行");
        }
        out_json(&v);
    } else {
        println!();
        println!(
            "{}   {} 个文件 / {}   分支 {}",
            if r.ok { "成功" } else { "失败" },
            nfiles,
            kb(bytes),
            branch
        );
    }
    Outcome::Exit(if r.ok { E_OK } else { E_FAIL })
}

fn cmd_selftest(args: &Args) -> Outcome {
    let j = args.is_json();
    let cases = [
        "https://github.com/torvalds/linux",
        "https://github.com/torvalds/linux/blob/master/README",
        "https://github.com/owner/repo/releases/download/v1.0/app.zip",
        "https://github.com/owner/repo/archive/refs/heads/main.zip",
        "git@github.com:octocat/Hello-World.git",
        "octocat/Hello-World",
        "https://raw.githubusercontent.com/vuejs/vue/dev/README.md",
        "github.com/microsoft/vscode/tree/main/src",
    ];

    let mut pass = 0usize;
    let mut case_json: Vec<Value> = Vec::new();
    for c in cases {
        match links::parse(c) {
            Some(p) => {
                let rows = links::rows(&p);
                pass += 1;
                if j {
                    case_json.push(json!({
                        "input": c,
                        "ok": true,
                        "repo": format!("{}/{}", p.owner, p.repo),
                        "type": p.kind.label(),
                        "links": rows.len(),
                    }));
                } else {
                    println!(
                        "[OK]   {:<58} -> {}/{}  {}  生成 {} 条通道",
                        c,
                        p.owner,
                        p.repo,
                        p.kind.label(),
                        rows.len()
                    );
                }
            }
            None => {
                if j {
                    case_json.push(json!({ "input": c, "ok": false }));
                } else {
                    println!("[FAIL] {}", c);
                }
            }
        }
    }

    let rs = channels::probe_all();
    let alive = rs.iter().filter(|r| r.ok).count();

    if j {
        let ch: Vec<Value> = rs
            .iter()
            .map(|r| json!({ "name": r.name, "ok": r.ok, "ms": r.ms }))
            .collect();
        out_json(&json!({
            "ok": pass == cases.len(),
            "data": {
                "parse_pass": pass,
                "parse_total": cases.len(),
                "parse_cases": case_json,
                "channels_alive": alive,
                "channels_total": rs.len(),
                "channels": ch,
            }
        }));
    } else {
        println!();
        println!("链接解析 {}/{}", pass, cases.len());
        println!("通道可用 {}/{}", alive, rs.len());
    }

    Outcome::Exit(if pass == cases.len() { E_OK } else { E_FAIL })
}

// ---------------------------------------------------------------- 帮助

fn help_for(cmd: &str) -> i32 {
    match cmd {
        "search" => {
            println!("用法：connect-github search <关键词> [选项]");
            println!();
            println!("选项");
            println!("  --sort best|stars|updated   排序，默认 best（最佳匹配）");
            println!("  --page N                    页码，从 1 开始");
            println!("  --limit N                   返回条数上限，默认 20（接口每页 20 条）");
            println!("  --json                      输出 JSON");
            println!();
            println!("示例");
            println!("  connect-github search \"视频剪辑\"");
            println!("  connect-github search rust gui --sort stars --limit 5");
            println!("  connect-github search ffmpeg --json | jq -r '.data.items[].full_name'");
        }
        "repo" => {
            println!("用法：connect-github repo <owner/repo> [--json]");
            println!();
            println!("输出星数、Fork、Issue、语言、许可证、体积、默认分支、更新时间、");
            println!("以及网页 / 镜像 / 源码包三个地址。");
        }
        "readme" => {
            println!("用法：connect-github readme <owner/repo> [--plain] [--json]");
            println!();
            println!("  --plain   去掉 markdown 标记，输出纯文本");
        }
        "ls" => {
            println!("用法：connect-github ls <owner/repo> [路径] [--branch B] [--json]");
            println!();
            println!("示例");
            println!("  connect-github ls mli/autocut");
            println!("  connect-github ls mli/autocut src");
        }
        "cat" => {
            println!("用法：connect-github cat <owner/repo> <文件路径> [--branch B] [--json]");
            println!();
            println!("直接输出文件原文到 stdout，可重定向保存：");
            println!("  connect-github cat mli/autocut README.md > readme.md");
        }
        "links" => {
            println!("用法：connect-github links <GitHub链接 | owner/repo> [--json]");
            println!();
            println!("支持：仓库主页 / blob 文件 / tree 目录 / raw / releases / archive /");
            println!("      git@ 地址 / owner/repo 简写");
        }
        "probe" => {
            println!("用法：connect-github probe [--json]");
            println!();
            println!("并发探测全部通道，输出可用性与毫秒耗时。");
        }
        "ssh" => {
            println!("用法：connect-github ssh [--json]");
            println!();
            println!("输出 git 版本、密钥路径与公钥、可用 SSH 入口、认证结果。");
            println!("认证成功退出码 0，失败 2。");
        }
        "push" => {
            println!("用法：connect-github push <本地目录> <owner/repo> [分支] [选项]");
            println!();
            println!("选项");
            println!("  --message M   提交说明，默认 \"update from connect-github <版本>\"");
            println!("  --json        输出 JSON");
            println!();
            println!("前提：目标仓库已在 GitHub 上存在；本机有 git；公钥已登记。");
        }
        "selftest" => {
            println!("用法：connect-github selftest [--json]");
            println!();
            println!("跑链接解析用例并探测通道，任一解析失败则退出码非 0。");
        }
        "" => {
            println!("connect-github {} —— 不用梯子也能用 GitHub", VERSION);
            println!();
            println!("用法：connect-github <命令> [参数] [选项]");
            println!();
            println!("命令");
            println!("  search <关键词>                 搜索仓库");
            println!("  repo <owner/repo>               仓库详情");
            println!("  readme <owner/repo>             输出 README");
            println!("  ls <owner/repo> [路径]           列目录");
            println!("  cat <owner/repo> <文件>          输出文件内容");
            println!("  links <链接|owner/repo>         解析链接，生成可用通道");
            println!("  probe                           探测通道可用性");
            println!("  ssh                             SSH 通道状态（密钥/入口/认证）");
            println!("  push <目录> <owner/repo> [分支]   上传本地目录");
            println!("  selftest                        自检");
            println!("  gui                             打开图形界面");
            println!("  version                         版本号");
            println!("  help [命令]                     帮助");
            println!();
            println!("通用选项");
            println!("  --json    输出 JSON（stdout 只有 JSON，错误也走 JSON）");
            println!();
            println!("退出码  0 成功 / 1 参数错误 / 2 运行失败 / 3 未找到");
            println!();
            println!("完整文档见 CLI.md；作者 白乌龟（3147184593@qq.com）");
        }
        other => {
            eprintln!("没有 {} 的帮助，运行 `connect-github help`。", other);
            return E_USAGE;
        }
    }
    E_OK
}
