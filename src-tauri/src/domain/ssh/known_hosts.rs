//! 主机密钥记录（OpenSSH `known_hosts` 格式）。
//!
//! 两份文件各管一段：
//! - 应用自己的：用户确认过的指纹写这里，可以增删；
//! - 系统 OpenSSH 的 `~/.ssh/known_hosts`：只读复用，用户在终端里 ssh 过的机器
//!   进应用不必再确认一遍（`HashKnownHosts` 的哈希条目也认）。
//!
//! 查找顺序是「应用自己的优先」，所以用户在指纹变化提示里确认新指纹后，
//! 新记录会盖过系统文件里的旧记录，不需要去改系统文件。

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use hmac::{Hmac, Mac};
use sha1::Sha1;

use crate::config::{APP_DIR, KNOWN_HOSTS_FILE};

/// 默认落到 `%APPDATA%\CoreTerm\known_hosts`（Linux/macOS 落 `~/CoreTerm/known_hosts`）。
pub fn default_path() -> PathBuf {
    let base = std::env::var("APPDATA")
        .ok()
        .map(PathBuf::from)
        .or_else(|| std::env::var("HOME").ok().map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join(APP_DIR).join(KNOWN_HOSTS_FILE)
}

/// 系统 OpenSSH 客户端的 `known_hosts`；文件不存在时返回 `None`。
///
/// Windows 认 `USERPROFILE`（OpenSSH 自带的客户端读写这里），其余平台认 `HOME`。
pub fn system_path() -> Option<PathBuf> {
    let home = if cfg!(windows) {
        std::env::var("USERPROFILE")
            .ok()
            .or_else(|| std::env::var("HOME").ok())
    } else {
        std::env::var("HOME").ok()
    }?;
    let path = PathBuf::from(home).join(".ssh").join("known_hosts");
    path.is_file().then_some(path)
}

/// OpenSSH 的主机标识规则：22 端口省略，其他端口写 `[host]:port`。
pub fn host_key(host: &str, port: u16) -> String {
    if port == 22 {
        host.to_string()
    } else {
        format!("[{host}]:{port}")
    }
}

/// 返回该主机已保存的公钥（OpenSSH 一行格式：算法 + base64）。
pub fn lookup(path: &Path, hostkey: &str) -> Option<String> {
    let text = fs::read_to_string(path).ok()?;
    lookup_in(&text, hostkey)
}

/// 在一段 `known_hosts` 文本里找主机公钥。
///
/// 主机列可能是逗号分隔的多个别名，也可能是 `|1|salt|hash` 形式的哈希条目；
/// `@cert-authority` / `@revoked` 这类标记行语义不同，直接跳过。
fn lookup_in(text: &str, hostkey: &str) -> Option<String> {
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(hosts) = parts.next() else {
            continue;
        };
        if hosts.starts_with('@') {
            continue;
        }
        if !host_matches(hosts, hostkey) {
            continue;
        }
        let rest: Vec<&str> = parts.collect();
        if rest.len() >= 2 {
            return Some(rest.join(" "));
        }
    }
    None
}

/// 单个主机列是否匹配：支持逗号分隔的别名与 `HashKnownHosts` 的哈希条目。
fn host_matches(pattern: &str, hostkey: &str) -> bool {
    pattern.split(',').any(|p| {
        p.strip_prefix("|1|").map_or_else(
            || p.eq_ignore_ascii_case(hostkey),
            |hashed| hashed_matches(hashed, hostkey),
        )
    })
}

/// `|1|base64(salt)|base64(HMAC-SHA1(salt, host))` 形式的条目。
fn hashed_matches(rest: &str, hostkey: &str) -> bool {
    let Some((salt_b64, hash_b64)) = rest.split_once('|') else {
        return false;
    };
    let (Ok(salt), Ok(expected)) = (B64.decode(salt_b64), B64.decode(hash_b64)) else {
        return false;
    };
    let Ok(mut mac) = Hmac::<Sha1>::new_from_slice(&salt) else {
        return false;
    };
    mac.update(hostkey.as_bytes());
    mac.verify_slice(&expected).is_ok()
}

pub fn append(path: &Path, hostkey: &str, openssh_pubkey: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let mut f = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    writeln!(f, "{hostkey} {openssh_pubkey}")?;
    Ok(())
}

/// 删除某主机的记录（用于用户手动信任新指纹前清理旧记录）。
pub fn remove(path: &Path, hostkey: &str) -> std::io::Result<()> {
    let Ok(text) = fs::read_to_string(path) else {
        return Ok(());
    };
    let kept: Vec<&str> = text
        .lines()
        .filter(|l| l.split_whitespace().next() != Some(hostkey))
        .collect();
    let mut out = kept.join("\n");
    if !out.is_empty() {
        out.push('\n');
    }
    fs::write(path, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIB7 test";

    #[test]
    fn plain_host_matches_and_port_form_differs() {
        assert_eq!(
            lookup_in(&format!("example.com {KEY}\n"), "example.com").as_deref(),
            Some(KEY)
        );
        assert!(lookup_in(&format!("example.com {KEY}\n"), "[example.com]:2222").is_none());
        assert_eq!(
            lookup_in(&format!("[example.com]:2222 {KEY}\n"), "[example.com]:2222").as_deref(),
            Some(KEY)
        );
    }

    #[test]
    fn comma_separated_aliases_all_match() {
        let text = format!("a.example.com,b.example.com {KEY}\n");
        assert!(lookup_in(&text, "b.example.com").is_some());
        assert!(lookup_in(&text, "c.example.com").is_none());
    }

    #[test]
    fn hashed_entry_matches() {
        // 按 OpenSSH 的算法自己造一条哈希记录，确认解析路径可用
        let salt = b"0123456789abcdef";
        let mut mac = Hmac::<Sha1>::new_from_slice(salt).expect("HMAC 初始化");
        mac.update(b"secret.example.com");
        let hash = mac.finalize().into_bytes();
        let text = format!("|1|{}|{} {KEY}\n", B64.encode(salt), B64.encode(hash));
        assert_eq!(lookup_in(&text, "secret.example.com").as_deref(), Some(KEY));
        assert!(lookup_in(&text, "other.example.com").is_none());
    }

    #[test]
    fn marker_lines_are_skipped() {
        let text = format!("@cert-authority *.example.com {KEY}\n");
        assert!(lookup_in(&text, "host.example.com").is_none());
        let text = format!("@revoked example.com {KEY}\n");
        assert!(lookup_in(&text, "example.com").is_none());
    }
}
