//! 通道定义与并发探测

use std::time::{Duration, Instant};

pub struct Channel {
    pub name: &'static str,
    pub desc: &'static str,
    pub probe: &'static str,
}

pub const CHANNELS: &[Channel] = &[
    Channel {
        name: "gh-proxy.com",
        desc: "文件 / Releases / 源码包代理，同时支持 git clone",
        probe: "https://gh-proxy.com/https://raw.githubusercontent.com/octocat/Hello-World/master/README",
    },
    Channel {
        name: "gh-proxy.org",
        desc: "与 gh-proxy.com 同源的备用节点，主节点挂掉时顶上",
        probe: "https://gh-proxy.org/https://raw.githubusercontent.com/octocat/Hello-World/master/README",
    },
    Channel {
        name: "fastly.jsdelivr.net",
        desc: "全球 CDN 回源 GitHub，只适合取单个文件，不支持 clone",
        probe: "https://fastly.jsdelivr.net/gh/octocat/Hello-World@master/README",
    },
    Channel {
        name: "raw.gitcode.com",
        desc: "GitCode 镜像仓库的原始文件，仅对已收录的仓库有效",
        probe: "https://raw.gitcode.com/gh_mirrors/li/linux/raw/master/README",
    },
    Channel {
        name: "GitCode 镜像站",
        desc: "可当网页看的 GitHub 仓库镜像，看代码、README、提交历史",
        probe: "https://gitcode.com/gh_mirrors/li/linux",
    },
];

#[derive(Debug, Clone)]
pub struct ProbeResult {
    pub name: String,
    pub desc: String,
    pub ok: bool,
    pub ms: u128,
}

fn probe_one(ch: &Channel) -> ProbeResult {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(5))
        .timeout_read(Duration::from_secs(9))
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) gh-access/1.0")
        .build();

    let t0 = Instant::now();
    let res = agent.get(ch.probe).call();
    let ms = t0.elapsed().as_millis();
    let ok = match res {
        Ok(r) => r.status() == 200,
        Err(_) => false,
    };

    ProbeResult {
        name: ch.name.to_string(),
        desc: ch.desc.to_string(),
        ok,
        ms,
    }
}

/// 并发探测所有通道，返回结果（顺序与 CHANNELS 一致）
pub fn probe_all() -> Vec<ProbeResult> {
    let mut out: Vec<ProbeResult> = Vec::with_capacity(CHANNELS.len());
    std::thread::scope(|s| {
        let mut handles = Vec::with_capacity(CHANNELS.len());
        for ch in CHANNELS.iter() {
            handles.push(s.spawn(move || probe_one(ch)));
        }
        for h in handles {
            if let Ok(r) = h.join() {
                out.push(r);
            }
        }
    });
    out
}
