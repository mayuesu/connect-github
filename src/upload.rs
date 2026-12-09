//! 上传项目：把本地文件夹提交并推送到 GitHub（走 SSH，绕过 TLS 阻断）

use std::path::Path;
use std::process::Command;

pub struct PushResult {
    pub ok: bool,
    pub log: Vec<String>,
}

fn git(dir: &Path, args: &[&str], ssh_cmd: Option<&str>) -> Result<(bool, String), String> {
    let mut c = Command::new("git");
    c.current_dir(dir).args(args);
    if let Some(s) = ssh_cmd {
        c.env("GIT_SSH_COMMAND", s);
        c.env("GIT_TERMINAL_PROMPT", "0");
    }
    let out = c.output().map_err(|e| format!("调用 git 失败：{}", e))?;
    let mut text = String::from_utf8_lossy(&out.stdout).to_string();
    let err = String::from_utf8_lossy(&out.stderr).to_string();
    if !err.trim().is_empty() {
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(&err);
    }
    Ok((out.status.success(), text))
}

/// 是否有未提交改动
fn has_changes(dir: &Path) -> bool {
    match git(dir, &["status", "--porcelain"], None) {
        Ok((_, s)) => !s.trim().is_empty(),
        Err(_) => true,
    }
}

/// 主流程
pub fn push_folder(
    dir: &str,
    full: &str,
    branch: &str,
    message: &str,
    host: &str,
    port: u16,
    ssh_cmd: &str,
    progress: &mut dyn FnMut(String),
) -> PushResult {
    let mut log: Vec<String> = Vec::new();
    let mut say = |msg: String, log: &mut Vec<String>| {
        log.push(msg.clone());
        progress(msg);
    };

    let root = Path::new(dir);
    if !root.is_dir() {
        say(format!("目录不存在：{}", dir), &mut log);
        return PushResult { ok: false, log };
    }
    if full.split('/').count() != 2 || full.contains(' ') {
        say("仓库要写成 owner/repo 的形式".into(), &mut log);
        return PushResult { ok: false, log };
    }
    let branch = if branch.trim().is_empty() {
        "main"
    } else {
        branch.trim()
    };
    let message = if message.trim().is_empty() {
        "update from GitHubAccess"
    } else {
        message.trim()
    };

    // 1. 仓库初始化
    let is_repo = matches!(git(root, &["rev-parse", "--git-dir"], None), Ok((true, _)));
    if !is_repo {
        say("本地还不是 git 仓库，正在初始化…".into(), &mut log);
        match git(root, &["init"], None) {
            Ok((true, _)) => {}
            Ok((false, e)) | Err(e) => {
                say(format!("git init 失败：{}", e), &mut log);
                return PushResult { ok: false, log };
            }
        }
        let _ = git(root, &["checkout", "-b", branch], None);
    }

    // 2. 身份（没配过就临时配）
    let has_name = matches!(
        git(root, &["config", "user.name"], None),
        Ok((true, ref s)) if !s.trim().is_empty()
    );
    if !has_name {
        let _ = git(root, &["config", "user.name", "GitHubAccess"], None);
        let _ = git(root, &["config", "user.email", "gh-access@local"], None);
        say("已临时设置提交身份（可在仓库里改）".into(), &mut log);
    }

    // 3. 暂存
    say("正在收集文件…".into(), &mut log);
    if let Ok((false, e)) = git(root, &["add", "-A"], None) {
        say(format!("git add 失败：{}", e), &mut log);
    }

    // 4. 提交（没有改动就跳过）
    if has_changes(root) || !is_repo {
        say(format!("正在提交：{}", message), &mut log);
        match git(root, &["commit", "-m", message], None) {
            Ok((true, out)) => {
                let first = out.lines().next().unwrap_or("").to_string();
                say(format!("提交完成：{}", first), &mut log);
            }
            Ok((false, e)) => {
                if e.contains("nothing to commit") {
                    say("没有新改动，直接推送现有提交".into(), &mut log);
                } else {
                    say(format!("提交失败：{}", e.lines().take(3).collect::<Vec<_>>().join(" ")), &mut log);
                    return PushResult { ok: false, log };
                }
            }
            Err(e) => {
                say(e, &mut log);
                return PushResult { ok: false, log };
            }
        }
    } else {
        say("没有新改动，直接推送现有提交".into(), &mut log);
    }

    // 5. 远端
    let remote_url = format!("git@{}:{}.git", host, full);
    let existing = git(root, &["remote", "get-url", "origin"], None);
    match existing {
        Ok((true, url)) if url.trim() == remote_url => {}
        _ => {
            let _ = git(root, &["remote", "remove", "origin"], None);
            if let Ok((false, e)) = git(root, &["remote", "add", "origin", &remote_url], None) {
                say(format!("设置远端失败：{}", e), &mut log);
                return PushResult { ok: false, log };
            }
        }
    }
    say(format!("远端：{}（端口 {}）", remote_url, port), &mut log);

    // 6. 推送
    say("正在推送到 GitHub…".into(), &mut log);
    let refspec = format!("HEAD:refs/heads/{}", branch);
    match git(root, &["push", "-u", "origin", &refspec], Some(ssh_cmd)) {
        Ok((true, out)) => {
            let tail = out
                .lines()
                .filter(|l| !l.trim().is_empty())
                .take(4)
                .collect::<Vec<_>>()
                .join("\n");
            if !tail.is_empty() {
                say(tail, &mut log);
            }
            say(
                format!(
                    "推送成功 → https://github.com/{}/tree/{}",
                    full, branch
                ),
                &mut log,
            );
            PushResult { ok: true, log }
        }
        Ok((false, out)) => {
            let mut hint = String::new();
            if out.contains("Permission denied") {
                hint = String::from(
                    "对方的密钥没登记，或这个密钥没有该仓库的写权限。先去 GitHub 添加公钥 / 部署密钥。",
                );
            } else if out.contains("does not exist") || out.contains("Repository not found") {
                hint = String::from("仓库不存在，或者密钥无权访问。请先在 GitHub 上建好这个仓库。");
            } else if out.contains("rejected") || out.contains("non-fast-forward") {
                hint = String::from("远端有你本地没有的提交。可以先拉取合并，或改用强制推送。");
            } else if out.contains("Could not resolve hostname") {
                hint = String::from("域名解析失败（本机 DNS 被污染）。请改用真实 IP 入口。");
            }
            let shown = out.lines().take(6).collect::<Vec<_>>().join("\n");
            say(shown, &mut log);
            if !hint.is_empty() {
                say(hint, &mut log);
            }
            PushResult { ok: false, log }
        }
        Err(e) => {
            say(e, &mut log);
            PushResult { ok: false, log }
        }
    }
}

/// 统计目录里的文件数（用于上传前提示）
pub fn count_files(dir: &str) -> (usize, u64) {
    let mut n = 0usize;
    let mut size = 0u64;
    let mut stack = vec![std::path::PathBuf::from(dir)];
    while let Some(d) = stack.pop() {
        let rd = match std::fs::read_dir(&d) {
            Ok(r) => r,
            Err(_) => continue,
        };
        for e in rd.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().to_string();
            if name == ".git" {
                continue;
            }
            if let Ok(md) = e.metadata() {
                if md.is_dir() {
                    stack.push(p);
                } else {
                    n += 1;
                    size += md.len();
                }
            }
        }
        if n > 20000 {
            break;
        }
    }
    (n, size)
}
