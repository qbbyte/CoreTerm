//! 端口占用扫描：优先 `ss`，退回 `netstat`。
//!
//! 只列**监听**端口（`-l`），也就是"谁占着这个端口在等连接"。已建立的连接
//! 属于连接追踪（`ss -tnp`），和"占用"不是一件事，这里不列。
//!
//! 两条真实限制，都如实反映到前端而不是假装没有：
//!
//! - **进程名要 root**。普通用户只能看到自己名下进程的 `users:(...)`，
//!   其余条目的进程名为空，`limited` 会置位让界面提示一句。
//! - **命令可能不存在**。极简镜像里 `ss` 和 `netstat` 都未必有；
//!   两个都没有时返回 `source` 为空并给出原因，不返回空列表冒充"没有端口"。
//!
//! IPv4 与 IPv6 的同一条监听会被合并（`0.0.0.0:80` + `[::]:80` 算一个）。

use serde::Serialize;

use crate::config::PORT_SCAN_TIMEOUT;
use crate::domain::ssh::{exec_privileged, SshState};
use crate::error::AppResult;

/// 两条命令一起发：先看 `ss` 有没有输出，没有再退 `netstat`。
/// 不加 `-H`，老版本 iproute2 不支持；表头行靠协议名过滤掉。
const SCAN_CMD: &str = concat!(
    "echo '@ss'; ss -tulnp 2>/dev/null; ",
    "echo '@netstat'; netstat -tulnp 2>/dev/null; ",
    "echo '@end'"
);

/// 一条监听记录。
#[derive(Serialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct PortEntry {
    /// `tcp` / `tcp6` / `udp` / `udp6`
    pub proto: String,
    /// 绑定地址：`0.0.0.0` / `[::]` / `127.0.0.1`，通配统一成 `*`
    pub addr: String,
    pub port: u16,
    /// `LISTEN` / `UNCONN`
    pub state: String,
    /// 进程名；无权限或拿不到时为空
    pub process: String,
    /// 0 表示未知
    pub pid: u32,
}

/// 一次扫描的结果。
#[derive(Serialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct PortList {
    pub entries: Vec<PortEntry>,
    /// 实际用的是 `ss` 还是 `netstat`；空串表示两者都不可用
    pub source: String,
    /// 进程名是否因权限不足而缺失
    pub limited: bool,
    /// 拿不到数据时的原因
    pub error: String,
}

/// 扫一次。
///
/// `sudo` 的处理与防火墙那边一致：给了就以 root 跑，进程名与 pid 才看得全。
///
/// # Errors
///
/// 会话已断开、通道打不开、sudo 口令错，或超过 [`PORT_SCAN_TIMEOUT`] 没有收完。
pub(crate) async fn list(state: &SshState, id: &str, sudo: Option<&str>) -> AppResult<PortList> {
    let raw = exec_privileged(state, id, SCAN_CMD, sudo, PORT_SCAN_TIMEOUT).await?;
    Ok(parse(&raw))
}

fn parse(text: &str) -> PortList {
    let mut ss_lines: Vec<&str> = Vec::new();
    let mut ns_lines: Vec<&str> = Vec::new();
    let mut section = "";

    for line in text.lines() {
        if let Some(key) = line.strip_prefix('@') {
            section = key.trim();
            continue;
        }
        match section {
            "ss" => ss_lines.push(line),
            "netstat" => ns_lines.push(line),
            _ => {}
        }
    }

    let has_ss = ss_lines.iter().any(|l| !l.trim().is_empty());
    let has_netstat = ns_lines.iter().any(|l| !l.trim().is_empty());

    let (source, mut entries) = if has_ss {
        ("ss", parse_ss(&ss_lines))
    } else if has_netstat {
        ("netstat", parse_netstat(&ns_lines))
    } else {
        ("", Vec::new())
    };

    let error = if source.is_empty() {
        "远端没有 ss 或 netstat，无法列出端口（可安装 iproute2 或 net-tools）".to_string()
    } else {
        String::new()
    };

    entries = merge(entries);

    // 有端口却一个进程名都没有，基本就是权限不够，而不是真的都没进程
    let limited = !entries.is_empty() && entries.iter().all(|e| e.process.is_empty());

    PortList {
        entries,
        source: source.to_string(),
        limited,
        error,
    }
}

/// `ss -tulnp` 一行：
///
/// ```text
/// tcp   LISTEN 0      128          0.0.0.0:22        0.0.0.0:*    users:(("sshd",pid=567,fd=3))
/// ```
///
/// 表头行首列是 `Netid`，按协议名过滤自然就跳过了。
fn parse_ss(lines: &[&str]) -> Vec<PortEntry> {
    lines
        .iter()
        .filter_map(|line| {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() < 5 || !is_proto(parts[0]) {
                return None;
            }
            let (addr, port) = split_addr(parts[4]);
            let (process, pid) = parts
                .get(6)
                .map_or((String::new(), 0), |s| parse_ss_proc(s));
            Some(PortEntry {
                proto: parts[0].to_string(),
                addr,
                port,
                state: parts[1].to_string(),
                process,
                pid,
            })
        })
        .collect()
}

/// `netstat -tulnp` 一行：
///
/// ```text
/// tcp        0      0 0.0.0.0:22              0.0.0.0:*               LISTEN      567/sshd
/// udp        0      0 0.0.0.0:68              0.0.0.0:*                           1234/dhclient
/// ```
///
/// UDP 行没有 state 列，token 数会少一个，按长度分开处理。
fn parse_netstat(lines: &[&str]) -> Vec<PortEntry> {
    lines
        .iter()
        .filter_map(|line| {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() < 5 || !is_proto(parts[0]) {
                return None;
            }
            let (addr, port) = split_addr(parts[3]);
            let (state, proc_field) = if parts.len() >= 7 {
                (parts[5].to_string(), parts[6])
            } else {
                (String::new(), parts.get(5).copied().unwrap_or_default())
            };
            let (process, pid) = parse_netstat_proc(proc_field);
            Some(PortEntry {
                proto: parts[0].to_string(),
                addr,
                port,
                state,
                process,
                pid,
            })
        })
        .collect()
}

fn is_proto(s: &str) -> bool {
    matches!(s, "tcp" | "tcp6" | "udp" | "udp6")
}

/// `0.0.0.0:22` / `[::]:80` / `*:8080` / `:::22`（netstat 的 IPv6 写法）。
///
/// 从右往左找最后一个冒号，这样 IPv6 地址里的冒号不会把端口切走。
fn split_addr(s: &str) -> (String, u16) {
    let s = s.trim();
    if let Some(rest) = s.strip_prefix('[') {
        if let Some((host, port)) = rest.split_once("]:") {
            return (format!("[{host}]"), port.parse().unwrap_or(0));
        }
    }
    if let Some((host, port)) = s.rsplit_once(':') {
        return (host.to_string(), port.parse().unwrap_or(0));
    }
    (s.to_string(), 0)
}

/// `users:(("sshd",pid=567,fd=3))` → `("sshd", 567)`
fn parse_ss_proc(s: &str) -> (String, u32) {
    let name = s.split('"').nth(1).unwrap_or_default().to_string();
    let pid = s
        .split("pid=")
        .nth(1)
        .map(|rest| {
            rest.chars()
                .take_while(char::is_ascii_digit)
                .collect::<String>()
        })
        .and_then(|digits| digits.parse().ok())
        .unwrap_or(0);
    (name, pid)
}

/// `567/sshd` → `("sshd", 567)`
fn parse_netstat_proc(s: &str) -> (String, u32) {
    if let Some((pid, name)) = s.split_once('/') {
        return (name.to_string(), pid.parse().unwrap_or(0));
    }
    (String::new(), 0)
}

/// 合并 IPv4 / IPv6 的同一条监听，并按端口排序。
fn merge(list: Vec<PortEntry>) -> Vec<PortEntry> {
    let mut out: Vec<PortEntry> = Vec::with_capacity(list.len());

    for entry in list {
        let dup = out.iter_mut().find(|o| {
            o.port == entry.port
                && o.pid == entry.pid
                && o.process == entry.process
                && base_proto(&o.proto) == base_proto(&entry.proto)
        });

        if let Some(old) = dup {
            // 通配地址信息量最低，能用具体绑定就换成具体的
            if is_wild(&old.addr) && !is_wild(&entry.addr) {
                old.addr = entry.addr;
            }
            old.addr = normalize(&old.addr);
        } else {
            let mut entry = entry;
            entry.addr = normalize(&entry.addr);
            out.push(entry);
        }
    }

    out.sort_by(|a, b| a.port.cmp(&b.port).then_with(|| a.proto.cmp(&b.proto)));
    out
}

fn base_proto(proto: &str) -> &str {
    proto.trim_end_matches('6')
}

fn is_wild(addr: &str) -> bool {
    matches!(addr, "" | "*" | "0.0.0.0" | "[::]" | "::")
}

/// 通配统一写成 `*`，界面上比 `0.0.0.0` 短，也和 `ss` 自己的写法一致。
fn normalize(addr: &str) -> String {
    if is_wild(addr) {
        "*".to_string()
    } else {
        addr.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "@ss
Netid State  Recv-Q Send-Q Local Address:Port Peer Address:Port Process
tcp   LISTEN 0      128          0.0.0.0:22        0.0.0.0:*    users:((\"sshd\",pid=567,fd=3))
tcp   LISTEN 0      511          0.0.0.0:80        0.0.0.0:*    users:((\"nginx\",pid=890,fd=6))
tcp   LISTEN 0      4096               *:8080           *:*      users:((\"node\",pid=1234,fd=21))
tcp   LISTEN 0      511            [::]:80           [::]:*    users:((\"nginx\",pid=890,fd=7))
udp   UNCONN 0      0            127.0.0.1:323       0.0.0.0:*    users:((\"chronyd\",pid=345,fd=5))
@end
";

    const NETSTAT_SAMPLE: &str = "@ss
@netstat
tcp        0      0 0.0.0.0:22              0.0.0.0:*               LISTEN      567/sshd
udp        0      0 0.0.0.0:68              0.0.0.0:*                           1234/dhclient
tcp6       0      0 :::443                   :::*                    LISTEN      890/nginx
@end
";

    #[test]
    fn parses_ss_and_merges_v4_v6() {
        let got = parse(SAMPLE);
        assert_eq!(got.source, "ss");
        // 22 / 80 / 323 / 8080，80 的 v4 与 v6 合成一条
        assert_eq!(got.entries.len(), 4);
        assert_eq!(got.entries[0].port, 22);
        assert_eq!(got.entries[0].process, "sshd");
        assert_eq!(got.entries[0].pid, 567);
        // 通配地址统一成 *
        assert_eq!(got.entries[0].addr, "*");
        assert_eq!(got.entries[1].port, 80);
        assert_eq!(got.entries[1].process, "nginx");
        assert_eq!(got.entries[3].port, 8080);
        assert!(!got.limited);
    }

    #[test]
    fn falls_back_to_netstat() {
        let got = parse(NETSTAT_SAMPLE);
        assert_eq!(got.source, "netstat");
        assert_eq!(got.entries.len(), 3);
        assert_eq!(got.entries[0].port, 22);
        assert_eq!(got.entries[0].process, "sshd");
        // UDP 行没有 state 列，仍要能取到进程
        assert_eq!(got.entries[1].port, 68);
        assert_eq!(got.entries[1].process, "dhclient");
        // netstat 的 IPv6 写法 :::443
        assert_eq!(got.entries[2].port, 443);
        assert_eq!(got.entries[2].process, "nginx");
    }

    #[test]
    fn marks_limited_when_no_process_visible() {
        let raw = "@ss
tcp   LISTEN 0      128          0.0.0.0:22        0.0.0.0:*
@netstat
@end
";
        let got = parse(raw);
        assert_eq!(got.entries.len(), 1);
        assert!(got.limited);
    }

    #[test]
    fn reports_missing_tools() {
        let got = parse("@ss\n@netstat\n@end\n");
        assert!(got.source.is_empty());
        assert!(got.entries.is_empty());
        assert!(got.error.contains("ss"));
    }
}
