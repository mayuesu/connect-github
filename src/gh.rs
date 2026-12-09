//! GitHub API 访问层：所有请求都经由 gh-proxy 中转（api.github.com 直连被墙）
//!
//! 只依赖 uReq + serde_json，请求在调用方线程执行（GUI 用后台线程调）。

use std::time::Duration;

/// 中转前缀，按顺序尝试
const MIRRORS: &[&str] = &["https://gh-proxy.com/", "https://gh-proxy.org/"];

pub const PER_PAGE: u32 = 20;

#[derive(Clone, Debug, Default)]
pub struct Item {
    pub full_name: String,
    pub desc: String,
    pub stars: u64,
    pub forks: u64,
    pub lang: String,
    pub updated: String,
    pub url: String,
    pub archived: bool,
    pub topics: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Page {
    pub total: u64,
    pub items: Vec<Item>,
}

#[derive(Clone, Debug, Default)]
pub struct Detail {
    pub full_name: String,
    pub desc: String,
    pub stars: u64,
    pub forks: u64,
    pub issues: u64,
    pub lang: String,
    pub license: String,
    pub updated: String,
    pub branch: String,
    pub size_kb: u64,
    pub archived: bool,
    pub homepage: String,
    pub topics: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Entry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub size: u64,
}

fn trunc(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        s.chars().take(n).collect::<String>()
    }
}

/// 极简 URL 编码（query 用）
pub fn urlencode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char)
            }
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

/// 经中转取文本，依次尝试各镜像
fn get(url: &str) -> Result<String, String> {
    let mut last = String::from("没有可用的中转通道");
    for m in MIRRORS {
        let full = format!("{}{}", m, url);
        let agent = ureq::AgentBuilder::new()
            .timeout(Duration::from_secs(30))
            .build();
        let req = agent
            .get(&full)
            .set("User-Agent", "GitHubAccess/1.1 (Rust)")
            .set("Accept", "application/vnd.github+json");
        match req.call() {
            Ok(r) => match r.into_string() {
                Ok(s) => return Ok(s),
                Err(e) => last = format!("读取响应失败：{e}"),
            },
            Err(ureq::Error::Status(code, r)) => {
                let body = r.into_string().unwrap_or_default();
                last = match code {
                    403 | 429 => {
                        let hint = if body.contains("rate limit") {
                            "GitHub 接口限流（每小时 60 次 / 搜索每分钟 10 次）"
                        } else {
                            "被拒绝访问"
                        };
                        format!("{hint}（HTTP {code}）")
                    }
                    404 => "目标不存在（HTTP 404）".to_string(),
                    _ => format!("HTTP {code}：{}", trunc(&body, 100)),
                };
            }
            Err(e) => last = format!("连接失败：{e}"),
        }
    }
    Err(last)
}

fn num(v: &serde_json::Value, k: &str) -> u64 {
    v.get(k).and_then(|x| x.as_u64()).unwrap_or(0)
}

fn s(v: &serde_json::Value, k: &str) -> String {
    v.get(k)
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string()
}

fn str_list(v: &serde_json::Value, k: &str) -> Vec<String> {
    v.get(k)
        .and_then(|x| x.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|i| i.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default()
}

fn parse_item(v: &serde_json::Value) -> Item {
    Item {
        full_name: s(v, "full_name"),
        desc: s(v, "description"),
        stars: num(v, "stargazers_count"),
        forks: num(v, "forks_count"),
        lang: s(v, "language"),
        updated: s(v, "pushed_at"),
        url: s(v, "html_url"),
        archived: v.get("archived").and_then(|x| x.as_bool()).unwrap_or(false),
        topics: str_list(v, "topics"),
    }
}

fn date_only(iso: &str) -> String {
    if iso.len() >= 10 {
        iso[..10].to_string()
    } else {
        iso.to_string()
    }
}

/// 搜索仓库；sort 为空=最佳匹配，"stars"=最多星，"updated"=最近更新
pub fn search(q: &str, sort: &str, page: u32) -> Result<Page, String> {
    let mut url = format!(
        "https://api.github.com/search/repositories?q={}&per_page={}&page={}",
        urlencode(q),
        PER_PAGE,
        page
    );
    if !sort.is_empty() {
        url.push_str(&format!("&sort={}&order=desc", sort));
    }
    let body = get(&url)?;
    let v: serde_json::Value =
        serde_json::from_str(&body).map_err(|e| format!("返回内容不是 JSON：{e}"))?;
    if let Some(msg) = v.get("message").and_then(|m| m.as_str()) {
        return Err(format!("GitHub 返回：{msg}"));
    }
    let total = num(&v, "total_count");
    let items = v
        .get("items")
        .and_then(|x| x.as_array())
        .map(|a| a.iter().map(parse_item).collect())
        .unwrap_or_default();
    Ok(Page { total, items })
}

/// 单仓库详情
pub fn repo(full: &str) -> Result<Detail, String> {
    let url = format!("https://api.github.com/repos/{}", full);
    let body = get(&url)?;
    let v: serde_json::Value =
        serde_json::from_str(&body).map_err(|e| format!("返回内容不是 JSON：{e}"))?;
    if let Some(msg) = v.get("message").and_then(|m| m.as_str()) {
        return Err(format!("GitHub 返回：{msg}"));
    }
    Ok(Detail {
        full_name: s(&v, "full_name"),
        desc: s(&v, "description"),
        stars: num(&v, "stargazers_count"),
        forks: num(&v, "forks_count"),
        issues: num(&v, "open_issues_count"),
        lang: s(&v, "language"),
        license: v
            .get("license")
            .and_then(|l| l.get("spdx_id"))
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string(),
        updated: date_only(&s(&v, "pushed_at")),
        branch: s(&v, "default_branch"),
        size_kb: num(&v, "size"),
        archived: v.get("archived").and_then(|x| x.as_bool()).unwrap_or(false),
        homepage: s(&v, "homepage"),
        topics: str_list(&v, "topics"),
    })
}

/// base64 解码（GitHub contents 接口用）
fn b64decode(input: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4 + 3);
    let mut buf: u32 = 0;
    let mut bits: u32 = 0;
    for c in input.bytes() {
        let val = match c {
            b'A'..=b'Z' => (c - b'A') as u32,
            b'a'..=b'z' => (c - b'a') as u32 + 26,
            b'0'..=b'9' => (c - b'0') as u32 + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            b'\n' | b'\r' | b' ' | b'\t' => continue,
            _ => continue,
        };
        buf = (buf << 6) | val;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xFF) as u8);
        }
    }
    out
}

/// README 正文
pub fn readme(full: &str) -> Result<String, String> {
    let url = format!("https://api.github.com/repos/{}/readme", full);
    let body = get(&url)?;
    let v: serde_json::Value =
        serde_json::from_str(&body).map_err(|e| format!("返回内容不是 JSON：{e}"))?;
    if let Some(msg) = v.get("message").and_then(|m| m.as_str()) {
        return Err(format!("没有取到 README：{msg}"));
    }
    let content: String = s(&v, "content").chars().filter(|c| *c != '\n').collect();
    let raw = b64decode(&content);
    Ok(String::from_utf8_lossy(&raw).to_string())
}

/// 目录列表
pub fn tree(full: &str, path: &str, branch: &str) -> Result<Vec<Entry>, String> {
    let url = format!(
        "https://api.github.com/repos/{}/contents/{}?ref={}",
        full,
        urlencode(path),
        urlencode(branch)
    );
    let body = get(&url)?;
    let v: serde_json::Value =
        serde_json::from_str(&body).map_err(|e| format!("返回内容不是 JSON：{e}"))?;
    if let Some(msg) = v.get("message").and_then(|m| m.as_str()) {
        return Err(format!("列目录失败：{msg}"));
    }
    let arr = match v.as_array() {
        Some(a) => a,
        None => return Ok(Vec::new()),
    };
    let mut out: Vec<Entry> = arr
        .iter()
        .map(|e| Entry {
            name: s(e, "name"),
            path: s(e, "path"),
            is_dir: s(e, "type") == "dir",
            size: num(e, "size"),
        })
        .collect();
    // 目录在前，同类按名字排序
    out.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Ok(out)
}

/// 单文件内容（仅文本文件）
pub fn file(full: &str, path: &str, branch: &str) -> Result<String, String> {
    let url = format!(
        "https://api.github.com/repos/{}/contents/{}?ref={}",
        full,
        urlencode(path),
        urlencode(branch)
    );
    let body = get(&url)?;
    let v: serde_json::Value =
        serde_json::from_str(&body).map_err(|e| format!("返回内容不是 JSON：{e}"))?;
    if let Some(msg) = v.get("message").and_then(|m| m.as_str()) {
        return Err(format!("读文件失败：{msg}"));
    }
    let size = num(&v, "size");
    if size > 400_000 {
        return Err(format!("文件太大（{:.0} KB），这里只读 400 KB 以内的文本", size as f64 / 1024.0));
    }
    let content: String = s(&v, "content").chars().filter(|c| *c != '\n').collect();
    if content.is_empty() {
        return Err("这个文件不是文本内容（可能是二进制或子模块）".to_string());
    }
    let raw = b64decode(&content);
    Ok(String::from_utf8_lossy(&raw).to_string())
}

/// 给前端的快捷链接
pub fn mirror_url(full: &str) -> String {
    let repo = full.split('/').nth(1).unwrap_or("");
    let p: String = repo.chars().take(2).collect::<String>().to_lowercase();
    format!("https://gitcode.com/gh_mirrors/{}/{}", p, repo)
}

pub fn proxy_page(full: &str) -> String {
    format!("https://gh-proxy.com/https://github.com/{}", full)
}

pub fn zip_url(full: &str, branch: &str) -> String {
    format!(
        "https://gh-proxy.com/https://github.com/{}/archive/refs/heads/{}.zip",
        full,
        if branch.is_empty() { "main" } else { branch }
    )
}
