//! SSH 通道：密钥管理 + 认证测试
//!
//! 背景：本机 DNS 被污染（github.com 解析到 199.59.149.x 假 IP），TLS 被 SNI 阻断，
//! 但 SSH 不走 TLS，只要用真实 IP 就能连上。

use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

/// GitHub SSH 官方入口的真实 IP（443 端口，绕过 22 端口封锁）
pub const SSH_HOSTS: &[(&str, u16)] = &[
    ("140.82.113.35", 443),
    ("140.82.112.35", 443),
    ("140.82.114.35", 443),
    ("140.82.116.35", 443),
    ("140.82.113.4", 22),
    ("140.82.112.4", 22),
];

pub fn home_ssh() -> PathBuf {
    let home = std::env::var("USERPROFILE").unwrap_or_else(|_| "C:\\".to_string());
    PathBuf::from(home).join(".ssh")
}

/// 本程序专用的密钥路径
pub fn key_path() -> PathBuf {
    home_ssh().join("gh_access_key")
}

pub fn pub_path() -> PathBuf {
    home_ssh().join("gh_access_key.pub")
}

/// 本程序专用的 known_hosts，避免污染系统的那一份，
/// 也避免用 "NUL" 这种写法（ssh 会在当前目录建同名文件）
pub fn known_hosts_path() -> PathBuf {
    home_ssh().join("gh_access_known_hosts")
}

fn run(cmd: &str, args: &[&str]) -> Result<(bool, String), String> {
    let out = Command::new(cmd)
        .args(args)
        .output()
        .map_err(|e| format!("执行 {} 失败：{}", cmd, e))?;
    let mut s = String::from_utf8_lossy(&out.stdout).to_string();
    s.push_str(&String::from_utf8_lossy(&out.stderr));
    Ok((out.status.success(), s))
}

/// 探活：返回第一个能连上的入口
pub fn pick_endpoint() -> Option<(String, u16)> {
    use std::sync::mpsc;
    let (tx, rx) = mpsc::channel();
    for (host, port) in SSH_HOSTS {
        let (h, p) = (host.to_string(), *port);
        let t = tx.clone();
        std::thread::spawn(move || {
            let addr = format!("{}:{}", h, p);
            let ok = addr
                .parse::<SocketAddr>()
                .ok()
                .and_then(|a| {
                    TcpStream::connect_timeout(&a, Duration::from_secs(6))
                        .ok()
                        .map(|_| ())
                })
                .is_some();
            if ok {
                let _ = t.send((h, p));
            }
        });
        let _ = port;
    }
    drop(tx);
    rx.recv_timeout(Duration::from_secs(8)).ok()
}

/// 确保存在密钥对；已存在则复用
pub fn ensure_key() -> Result<String, String> {
    let kp = key_path();
    if kp.exists() {
        return pubkey_text();
    }
    if let Some(dir) = kp.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let kp_s = kp.to_string_lossy().to_string();
    let comment = format!("gh-access@{}", std::env::var("COMPUTERNAME").unwrap_or_default());
    let (ok, out) = run(
        "ssh-keygen",
        &["-t", "ed25519", "-f", &kp_s, "-N", "", "-C", &comment],
    )?;
    if !ok && !kp.exists() {
        return Err(format!("生成密钥失败：{}", out));
    }
    pubkey_text()
}

pub fn pubkey_text() -> Result<String, String> {
    match std::fs::read_to_string(pub_path()) {
        Ok(s) => Ok(s.trim().to_string()),
        Err(_) => {
            // 私钥在但 .pub 丢了，尝试从私钥导出
            let kp = key_path();
            if !kp.exists() {
                return Err("还没有密钥".into());
            }
            let kp_s = kp.to_string_lossy().to_string();
            let (_, out) = run("ssh-keygen", &["-y", "-f", &kp_s])?;
            Ok(out.trim().to_string())
        }
    }
}

/// 拼 GIT_SSH_COMMAND（给 git 用）
pub fn git_ssh_command(key: &Path, host: &str, port: u16) -> String {
    let kh = known_hosts_path().to_string_lossy().replace('\\', "/");
    format!(
        "ssh -p {} -i \"{}\" -o HostKeyAlias={} -o StrictHostKeyChecking=accept-new -o UserKnownHostsFile=\"{}\" -o BatchMode=yes -o ConnectTimeout=15",
        port,
        key.to_string_lossy().replace('\\', "/"),
        host,
        kh
    )
}

/// 测试认证：成功时 GitHub 会回 "Hi <user>! You've successfully authenticated"
pub fn test_auth(host: &str, port: u16) -> Result<String, String> {
    let key = key_path();
    if !key.exists() {
        return Err("还没有生成密钥".into());
    }
    let key_s = key.to_string_lossy().to_string();
    let port_s = port.to_string();
    let target = format!("git@{}", host);
    let kh = known_hosts_path().to_string_lossy().to_string();
    let (ok, out) = run(
        "ssh",
        &[
            "-T",
            "-p",
            &port_s,
            "-i",
            &key_s,
            "-o",
            &format!("HostKeyAlias={}", host),
            "-o",
            "StrictHostKeyChecking=accept-new",
            "-o",
            &format!("UserKnownHostsFile={}", kh),
            "-o",
            "BatchMode=yes",
            "-o",
            "ConnectTimeout=15",
            &target,
        ],
    )?;
    if out.contains("successfully authenticated") || out.contains("Hi ") {
        return Ok(out.trim().to_string());
    }
    if out.contains("Permission denied") {
        return Err(String::from(
            "能连上 GitHub，但这个密钥还没登记到你的账号（Permission denied）",
        ));
    }
    if !ok && out.trim().is_empty() {
        return Err("连接失败，可能当前网络对 SSH 也有干扰，稍后再试".into());
    }
    Err(out.trim().to_string())
}

/// 用系统对话框选目录（借助 PowerShell，零额外依赖）
pub fn pick_folder() -> Option<String> {
    let script = r#"
Add-Type -AssemblyName System.Windows.Forms | Out-Null
$f = New-Object System.Windows.Forms.FolderBrowserDialog
$f.Description = '选择要上传的项目文件夹'
$f.ShowNewFolderButton = $false
if ($f.ShowDialog() -eq 'OK') { Write-Output $f.SelectedPath }
"#;
    let out = Command::new("powershell")
        .args(["-NoProfile", "-STA", "-Command", script])
        .output()
        .ok()?;
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

pub fn git_available() -> Option<String> {
    let out = Command::new("git").arg("--version").output().ok()?;
    if out.status.success() {
        Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        None
    }
}
