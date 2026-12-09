//! GitHub 链接解析与通道地址生成（纯逻辑，无网络）

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Repo,
    File,
    Dir,
    Release,
    Archive,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Repo => "仓库",
            Kind::File => "文件",
            Kind::Dir => "目录",
            Kind::Release => "Release",
            Kind::Archive => "源码包",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Parsed {
    pub owner: String,
    pub repo: String,
    pub kind: Kind,
    pub git_ref: Option<String>,
    pub path: Option<String>,
    pub sub: Option<String>,
    pub rest: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowKind {
    Web,
    Download,
    Command,
}

#[derive(Debug, Clone)]
pub struct Row {
    pub tag: &'static str,
    pub kind: RowKind,
    pub text: String,
    pub note: &'static str,
}

fn make_repo(owner: &str, repo: &str) -> Parsed {
    Parsed {
        owner: owner.to_string(),
        repo: repo.to_string(),
        kind: Kind::Repo,
        git_ref: None,
        path: None,
        sub: None,
        rest: None,
    }
}

fn strip_host<'a>(s: &'a str, host: &str) -> Option<&'a str> {
    let s = s
        .strip_prefix("https://")
        .or_else(|| s.strip_prefix("http://"))
        .unwrap_or(s);
    let s = s.strip_prefix("www.").unwrap_or(s);
    s.strip_prefix(host).map(|r| r.trim_start_matches('/'))
}

/// 仓库名前两个字符小写 —— GitCode 镜像的路径前缀规则
pub fn p2(repo: &str) -> String {
    repo.chars()
        .take(2)
        .flat_map(|c| c.to_lowercase())
        .collect::<String>()
}

pub fn parse(raw: &str) -> Option<Parsed> {
    let compact: String = raw.chars().filter(|c| !c.is_whitespace()).collect();
    if compact.is_empty() {
        return None;
    }
    let s = compact.strip_suffix(".git").unwrap_or(&compact).to_string();

    if let Some(rest) = s.strip_prefix("git@github.com:") {
        let p: Vec<&str> = rest.split('/').collect();
        if p.len() >= 2 && !p[0].is_empty() && !p[1].is_empty() {
            return Some(make_repo(p[0], p[1]));
        }
        return None;
    }

    if let Some(rest) = strip_host(&s, "raw.githubusercontent.com") {
        let p: Vec<&str> = rest.split('/').collect();
        if p.len() >= 4 {
            return Some(Parsed {
                owner: p[0].to_string(),
                repo: p[1].to_string(),
                kind: Kind::File,
                git_ref: Some(p[2].to_string()),
                path: Some(p[3..].join("/")),
                sub: None,
                rest: None,
            });
        }
    }

    if let Some(rest) = strip_host(&s, "github.com") {
        let mut it = rest.splitn(3, '/');
        let owner = it.next().unwrap_or("");
        let repo = it.next().unwrap_or("");
        let tail = it.next().unwrap_or("");
        if owner.is_empty() || repo.is_empty() {
            return None;
        }
        if tail.is_empty() {
            return Some(make_repo(owner, repo));
        }
        let segs: Vec<&str> = tail.split('/').collect();
        match segs[0] {
            "blob" | "raw" if segs.len() >= 3 => Some(Parsed {
                owner: owner.to_string(),
                repo: repo.to_string(),
                kind: Kind::File,
                git_ref: Some(segs[1].to_string()),
                path: Some(segs[2..].join("/")),
                sub: None,
                rest: None,
            }),
            "tree" if segs.len() >= 2 => Some(Parsed {
                owner: owner.to_string(),
                repo: repo.to_string(),
                kind: Kind::Dir,
                git_ref: Some(segs[1].to_string()),
                sub: if segs.len() > 2 {
                    Some(segs[2..].join("/"))
                } else {
                    None
                },
                path: None,
                rest: None,
            }),
            "releases" => Some(Parsed {
                owner: owner.to_string(),
                repo: repo.to_string(),
                kind: Kind::Release,
                git_ref: None,
                path: None,
                sub: None,
                rest: Some(format!("/{}", tail)),
            }),
            "archive" => Some(Parsed {
                owner: owner.to_string(),
                repo: repo.to_string(),
                kind: Kind::Archive,
                git_ref: None,
                path: None,
                sub: None,
                rest: Some(format!("/{}", tail)),
            }),
            _ => {
                let mut p = make_repo(owner, repo);
                p.rest = Some(format!("/{}", tail));
                Some(p)
            }
        }
    } else {
        let p: Vec<&str> = s.split('/').collect();
        if p.len() == 2 && !p[0].is_empty() && !p[1].is_empty() {
            return Some(make_repo(p[0], p[1]));
        }
        None
    }
}

pub fn rows(p: &Parsed) -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::new();
    let owner = p.owner.as_str();
    let repo = p.repo.as_str();
    let repo_page = format!("https://github.com/{}/{}", owner, repo);

    // 1. 镜像网页
    let mut mirror = format!("https://gitcode.com/gh_mirrors/{}/{}", p2(repo), repo);
    match p.kind {
        Kind::File => {
            if let (Some(r), Some(path)) = (&p.git_ref, &p.path) {
                mirror.push_str(&format!("/blob/{}/{}", r, path));
            }
        }
        Kind::Dir => {
            if let Some(r) = &p.git_ref {
                mirror.push_str(&format!("/tree/{}", r));
                if let Some(s) = &p.sub {
                    mirror.push('/');
                    mirror.push_str(s);
                }
            }
        }
        _ => {}
    }
    rows.push(Row {
        tag: "镜像网页",
        kind: RowKind::Web,
        text: mirror,
        note: "GitCode 镜像，能看代码和 README（热门仓库才有）",
    });

    // 2. 原始文件地址
    let raw_url = match (&p.kind, &p.git_ref, &p.path) {
        (Kind::File, Some(r), Some(path)) => Some(format!(
            "https://raw.githubusercontent.com/{}/{}/{}/{}",
            owner, repo, r, path
        )),
        _ => None,
    };

    // 3. 主通道目标
    let (target, note_main) = if let Some(u) = &raw_url {
        (u.clone(), "下载这个文件")
    } else if matches!(p.kind, Kind::Release | Kind::Archive) {
        (
            format!("{}{}", repo_page, p.rest.clone().unwrap_or_default()),
            "直接下载这个资产",
        )
    } else {
        let r = p.git_ref.clone().unwrap_or_else(|| "HEAD".to_string());
        (
            format!("{}/archive/{}.zip", repo_page, r),
            "仓库首页经代理只会拿到节点自己的欢迎页，所以这里给源码包 zip",
        )
    };

    rows.push(Row {
        tag: "主通道",
        kind: RowKind::Download,
        text: format!("https://gh-proxy.com/{}", target),
        note: note_main,
    });
    rows.push(Row {
        tag: "备用通道",
        kind: RowKind::Download,
        text: format!("https://gh-proxy.org/{}", target),
        note: "主通道抽风时换这个",
    });

    // 4. CDN / 镜像文件
    if let (Some(r), Some(path)) = (&p.git_ref, &p.path) {
        if raw_url.is_some() {
            rows.push(Row {
                tag: "CDN",
                kind: RowKind::Download,
                text: format!(
                    "https://fastly.jsdelivr.net/gh/{}/{}@{}/{}",
                    owner, repo, r, path
                ),
                note: "全球 CDN，取单文件通常最快",
            });
            rows.push(Row {
                tag: "镜像文件",
                kind: RowKind::Download,
                text: format!(
                    "https://raw.gitcode.com/gh_mirrors/{}/{}/raw/{}/{}",
                    p2(repo),
                    repo,
                    r,
                    path
                ),
                note: "仅当该仓库已被 GitCode 收录",
            });
        }
    }

    // 5. 命令行
    rows.push(Row {
        tag: "命令行",
        kind: RowKind::Command,
        text: format!("git clone https://gh-proxy.com/{}.git", repo_page),
        note: "在命令行执行；也可用 gclone.cmd 自动切通道",
    });

    // 6. 源码包
    if raw_url.is_some() {
        if let Some(r) = &p.git_ref {
            rows.push(Row {
                tag: "源码包",
                kind: RowKind::Download,
                text: format!(
                    "https://gh-proxy.com/https://github.com/{}/{}/archive/refs/heads/{}.zip",
                    owner, repo, r
                ),
                note: "下载该分支的 zip",
            });
        }
    }

    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_repo_root() {
        let p = parse("https://github.com/torvalds/linux").unwrap();
        assert_eq!(p.owner, "torvalds");
        assert_eq!(p.repo, "linux");
        assert_eq!(p.kind, Kind::Repo);
    }

    #[test]
    fn parses_blob() {
        let p = parse("https://github.com/torvalds/linux/blob/master/README").unwrap();
        assert_eq!(p.kind, Kind::File);
        assert_eq!(p.git_ref.as_deref(), Some("master"));
        assert_eq!(p.path.as_deref(), Some("README"));
    }

    #[test]
    fn parses_short_form() {
        let p = parse("octocat/Hello-World").unwrap();
        assert_eq!(p.repo, "Hello-World");
        assert_eq!(p2(&p.repo), "he");
    }
}
