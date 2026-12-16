//! 解析 `~/.ssh/config`，把主机条目转成可导入的会话候选。
//!
//! 只做"读"，不改用户的配置文件。语义按 OpenSSH 的规矩来：
//!
//! - `Host` 开启一个块，块内同名参数**首次出现**的值生效；
//! - 含 `*` / `?` / `!` 的 `Host` 是通配块，不产出一条具体会话；
//! - `Match` 之后的条件块整段跳过（无法在不看运行环境的情况下判定真假）；
//! - `Host` 之前的全局参数不导入（它们没有主机可归属）；
//! - `Include` 递归展开，最多 8 层，重复文件只读一次，避免互相包含成环。
//!
//! `ProxyJump` 与 `ProxyCommand` 只原样带出，不做语义解析 —— 前者由命令层
//! 转成跳板机配置，后者这一版不支持（会回报 warning）。

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::Serialize;

const DEFAULT_PORT: u16 = 22;
const MAX_INCLUDE_DEPTH: usize = 8;

/// 一条可导入的主机。字段与 `SessionMeta` 的对应关系：
/// `alias` → `name`，`identity_file` → `key_path`（`authType = key`）。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SshHost {
    /// `Host` 行里的第一个别名，最像人起的名字
    pub alias: String,
    /// `HostName`，缺省与 alias 相同
    pub host_name: String,
    /// 登录用户，缺省取当前系统用户名（与 ssh 一致）
    pub user: String,
    pub port: u16,
    /// `IdentityFile` 原值，可能含 `~`，由前端展开后再写入会话
    pub identity_file: String,
    /// `ProxyJump` 原值，形如 `user@host:port` 或 `host`
    pub proxy_jump: String,
    /// `ProxyCommand` 原值；这一版不导入，只用于给用户提示
    pub proxy_command: String,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanResult {
    pub hosts: Vec<SshHost>,
    /// 解析过程中的问题：文件不存在、Include 展开失败、ProxyCommand 未支持等
    pub warnings: Vec<String>,
    /// 实际读取的配置文件路径，设置面板与导入对话框都会展示
    pub path: String,
}

/// 读默认位置（`~/.ssh/config`）并解析。
pub(crate) fn scan() -> ScanResult {
    let Some(home) = home_dir() else {
        return ScanResult {
            hosts: Vec::new(),
            warnings: vec!["找不到用户主目录，无法定位 ~/.ssh/config".to_string()],
            path: String::new(),
        };
    };
    scan_path(&home.join(".ssh").join("config"))
}

/// 读指定文件并解析。拆出来是为了让测试能直接指向临时文件。
pub(crate) fn scan_path(path: &Path) -> ScanResult {
    let mut out = ScanResult {
        hosts: Vec::new(),
        warnings: Vec::new(),
        path: path.display().to_string(),
    };
    if !path.exists() {
        out.warnings
            .push(format!("{} 不存在，没有可导入的主机", path.display()));
        return out;
    }

    let user = system_user();
    let mut visited = HashSet::new();
    read_file(path, &user, 0, &mut visited, &mut out);

    // 同一个别名只留第一次出现的条目（OpenSSH 也是先匹配先生效）
    let mut seen = HashSet::new();
    out.hosts
        .retain(|h| seen.insert(h.alias.to_ascii_lowercase()));
    out
}

// ---------------------------------------------------------------- 递归读取

fn read_file(
    path: &Path,
    default_user: &str,
    depth: usize,
    visited: &mut HashSet<PathBuf>,
    out: &mut ScanResult,
) {
    if depth > MAX_INCLUDE_DEPTH {
        out.warnings.push(format!(
            "Include 层级超过 {MAX_INCLUDE_DEPTH} 层，已停止展开"
        ));
        return;
    }
    // 规范化失败（文件不存在等）时退回原路径，至少能防住同一路径的重复读取
    let key = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    if !visited.insert(key) {
        return;
    }
    let Ok(text) = std::fs::read_to_string(path) else {
        out.warnings
            .push(format!("读取 {} 失败，已跳过", path.display()));
        return;
    };

    let parsed = parse(&text, default_user);
    out.hosts.extend(parsed.hosts);
    if parsed.has_proxy_command.is_some() {
        out.warnings.push(format!(
            "{} 里有 ProxyCommand，这类主机这一版不导入（依赖本机已安装的对应命令）",
            path.display()
        ));
    }
    for include in parsed.includes {
        for target in expand_include(&include) {
            read_file(&target, default_user, depth + 1, visited, out);
        }
    }
}

/// 展开 `Include` 的取值：`~`、相对 `~/.ssh` 的路径、以及简单的 `*` / `?` 通配。
fn expand_include(raw: &str) -> Vec<PathBuf> {
    let expanded = expand_tilde(raw.trim());
    let base = if expanded.is_relative() {
        home_dir().map_or_else(|| expanded.clone(), |h| h.join(".ssh").join(&expanded))
    } else {
        expanded
    };

    let has_glob = base
        .file_name()
        .is_some_and(|n| n.to_string_lossy().contains(['*', '?']));
    if !has_glob {
        return if base.exists() {
            vec![base]
        } else {
            Vec::new()
        };
    }

    let Some(dir) = base.parent() else {
        return Vec::new();
    };
    let Some(pattern) = base.file_name().map(|n| n.to_string_lossy().to_string()) else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut hits: Vec<PathBuf> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter(|e| glob_match(&pattern, &e.file_name().to_string_lossy()))
        .map(|e| e.path())
        .collect();
    hits.sort();
    hits
}

/// 只支持 `*`（任意串）与 `?`（单字符）的极简通配，够覆盖 Include 的实际用法。
fn glob_match(pattern: &str, name: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let n: Vec<char> = name.chars().collect();
    let (mut pi, mut ni) = (0_usize, 0_usize);
    // 记录最近一次 `*` 的位置，失配时回溯
    let (mut star, mut mark) = (None, 0_usize);

    while ni < n.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == n[ni]) {
            pi += 1;
            ni += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = ni;
            pi += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            ni = mark;
        } else {
            return false;
        }
    }
    p[pi..].iter().all(|c| *c == '*')
}

// ---------------------------------------------------------------- 解析

#[derive(Default)]
struct Parsed {
    hosts: Vec<SshHost>,
    includes: Vec<String>,
    /// 出现过 ProxyCommand，用于给用户一条 warning（不含主机名，避免重复刷屏）
    has_proxy_command: Option<String>,
}

/// 单个 `Host` 块的累积状态。所有 `Option` 都靠"第一次赋值"来体现优先级。
#[derive(Default)]
struct Builder {
    alias: String,
    wildcard: bool,
    host_name: Option<String>,
    user: Option<String>,
    port: Option<u16>,
    identity: Option<String>,
    proxy_jump: Option<String>,
    proxy_command: Option<String>,
}

/// 纯函数解析，不碰文件系统，便于单测。
fn parse(text: &str, default_user: &str) -> Parsed {
    let mut out = Parsed::default();
    let mut current: Option<Builder> = None;
    let mut in_match = false;

    for raw in text.lines() {
        let line = strip_comment(raw).trim();
        if line.is_empty() {
            continue;
        }
        let Some((key, value)) = split_key_value(line) else {
            continue;
        };
        let key = key.to_ascii_lowercase();

        if key == "host" {
            if let Some(builder) = current.take() {
                flush(builder, default_user, &mut out.hosts);
            }
            in_match = false;
            current = Some(new_builder(value));
            continue;
        }
        if key == "match" {
            if let Some(builder) = current.take() {
                flush(builder, default_user, &mut out.hosts);
            }
            in_match = true;
            continue;
        }
        if in_match {
            continue;
        }
        if key == "include" {
            out.includes.push(unquote(value));
            continue;
        }

        // 第一个 Host 之前是全局参数，没有归属主机，跳过
        let Some(builder) = current.as_mut() else {
            continue;
        };
        // 通配块的决定已经定下，块内参数不再需要
        if builder.wildcard {
            continue;
        }

        match key.as_str() {
            "hostname" => set_once(&mut builder.host_name, value),
            "user" => set_once(&mut builder.user, value),
            "port" => {
                if builder.port.is_none() {
                    if let Ok(port) = unquote(value).parse::<u16>() {
                        builder.port = Some(port);
                    }
                }
            }
            "identityfile" => set_once(&mut builder.identity, value),
            "proxyjump" => set_once(&mut builder.proxy_jump, value),
            "proxycommand" => {
                // 记下来只为提示；`none` 是 OpenSSH 里"显式不要代理"的写法
                let command = unquote(value);
                if !command.eq_ignore_ascii_case("none") && out.has_proxy_command.is_none() {
                    out.has_proxy_command = Some(command.clone());
                }
                set_once(&mut builder.proxy_command, value);
            }
            _ => {}
        }
    }

    if let Some(builder) = current.take() {
        flush(builder, default_user, &mut out.hosts);
    }
    out
}

fn new_builder(value: &str) -> Builder {
    let aliases: Vec<&str> = value.split_whitespace().collect();
    let wildcard = aliases.is_empty()
        || aliases
            .iter()
            .any(|a| a.contains('*') || a.contains('?') || a.starts_with('!'));
    Builder {
        alias: aliases
            .first()
            .map_or_else(String::new, |a| (*a).to_string()),
        wildcard,
        ..Builder::default()
    }
}

/// 首次赋值生效：OpenSSH 是"先匹配到的值赢"，不是后者覆盖。
fn set_once(slot: &mut Option<String>, value: &str) {
    if slot.is_none() {
        *slot = Some(unquote(value));
    }
}

fn flush(builder: Builder, default_user: &str, out: &mut Vec<SshHost>) {
    let alias = builder.alias.trim().to_string();
    if alias.is_empty() || builder.wildcard {
        return;
    }
    let host_name = builder
        .host_name
        .filter(|h| !h.is_empty())
        .unwrap_or_else(|| alias.clone());
    let user = builder
        .user
        .filter(|u| !u.is_empty())
        .unwrap_or_else(|| default_user.to_string());
    out.push(SshHost {
        alias,
        host_name,
        user,
        port: builder.port.unwrap_or(DEFAULT_PORT),
        // 私钥路径必须落地成绝对路径：下游直接拿去读文件，不认 `~`
        identity_file: builder
            .identity
            .map(|p| expand_tilde(p.trim()).display().to_string())
            .unwrap_or_default(),
        proxy_jump: builder.proxy_jump.unwrap_or_default(),
        proxy_command: builder.proxy_command.unwrap_or_default(),
    });
}

/// 切掉行尾注释，但要放过引号里的 `#`（`ProxyCommand` 里偶尔会带）。
fn strip_comment(line: &str) -> &str {
    let mut quote: Option<char> = None;
    for (i, c) in line.char_indices() {
        match quote {
            Some(q) if c == q => quote = None,
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c == '#' => return &line[..i],
            Some(_) | None => {}
        }
    }
    line
}

/// 同时接受 `Key Value` 与 `Key=Value`。
fn split_key_value(line: &str) -> Option<(&str, &str)> {
    if let Some((k, v)) = line.split_once('=') {
        let k = k.trim();
        if !k.is_empty() && !k.contains(char::is_whitespace) {
            return Some((k, v.trim()));
        }
    }
    let mut parts = line.splitn(2, char::is_whitespace);
    let key = parts.next()?;
    Some((key, parts.next().unwrap_or("").trim()))
}

fn unquote(value: &str) -> String {
    let v = value.trim();
    if v.len() >= 2 {
        let first = v.chars().next().unwrap_or(' ');
        let last = v.chars().last().unwrap_or(' ');
        if (first == '"' && last == '"') || (first == '\'' && last == '\'') {
            return v[1..v.len() - 1].to_string();
        }
    }
    v.to_string()
}

fn expand_tilde(path: &str) -> PathBuf {
    if path == "~" {
        return home_dir().unwrap_or_else(|| PathBuf::from(path));
    }
    if let Some(rest) = path.strip_prefix("~/").or_else(|| path.strip_prefix("~\\")) {
        if let Some(home) = home_dir() {
            return home.join(rest);
        }
    }
    PathBuf::from(path)
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
}

fn system_user() -> String {
    std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hosts(text: &str) -> Vec<SshHost> {
        parse(text, "tester").hosts
    }

    #[test]
    fn 解析基本字段() {
        let list = hosts(
            "Host web1\n  HostName 10.0.1.11\n  User deploy\n  Port 2222\n  IdentityFile ~/.ssh/id_web\n",
        );
        assert_eq!(list.len(), 1);
        let h = &list[0];
        assert_eq!(h.alias, "web1");
        assert_eq!(h.host_name, "10.0.1.11");
        assert_eq!(h.user, "deploy");
        assert_eq!(h.port, 2222);
        // `~` 会被展开成绝对路径，测试只校验文件名部分
        assert!(h.identity_file.ends_with("id_web"), "{}", h.identity_file);
    }

    #[test]
    fn 缺省值按_ssh_语义补() {
        let list = hosts("Host db\n");
        assert_eq!(list[0].host_name, "db");
        assert_eq!(list[0].user, "tester");
        assert_eq!(list[0].port, 22);
    }

    #[test]
    fn 通配块不产出会话() {
        let list =
            hosts("Host *\n  User root\nHost web*\n  Port 2200\nHost real\n  HostName 1.2.3.4\n");
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].alias, "real");
    }

    #[test]
    fn 同名键首次生效() {
        let list = hosts("Host a\n  User first\n  User second\n  Port 2200\n  Port 2201\n");
        assert_eq!(list[0].user, "first");
        assert_eq!(list[0].port, 2200);
    }

    #[test]
    fn 支持等号写法() {
        let list = hosts("Host=eq\n HostName=10.0.0.9\n Port=2022\n");
        assert_eq!(list[0].alias, "eq");
        assert_eq!(list[0].host_name, "10.0.0.9");
        assert_eq!(list[0].port, 2022);
    }

    #[test]
    fn 注释与引号() {
        let list = hosts("Host q  # 行尾注释\n  HostName \"10.0.0.1\"\n");
        assert_eq!(list[0].alias, "q");
        assert_eq!(list[0].host_name, "10.0.0.1");
    }

    #[test]
    fn match_块整段忽略() {
        let list = hosts(
            "Host a\n  HostName 1.1.1.1\nMatch host a exec \"true\"\n  User nobody\nHost b\n  User bob\n",
        );
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].user, "tester");
        assert_eq!(list[1].user, "bob");
    }

    #[test]
    fn 端口非法回退_22() {
        let list = hosts("Host a\n  Port not-a-number\n");
        assert_eq!(list[0].port, 22);
    }

    #[test]
    fn 多别名取第一个并提取_proxy() {
        let list = hosts("Host api api.example.com\n  ProxyJump jump@bastion:2200\n");
        assert_eq!(list[0].alias, "api");
        assert_eq!(list[0].proxy_jump, "jump@bastion:2200");
    }

    #[test]
    fn 收集_include() {
        let parsed = parse("Include ~/.ssh/conf.d/*\nHost a\n", "tester");
        assert_eq!(parsed.includes, vec!["~/.ssh/conf.d/*".to_string()]);
        assert_eq!(parsed.hosts.len(), 1);
    }

    #[test]
    fn 通配匹配() {
        assert!(glob_match("*.conf", "work.conf"));
        assert!(glob_match("conf.d/*", "conf.d/a"));
        assert!(glob_match("a?c", "abc"));
        assert!(!glob_match("*.conf", "work.cfg"));
    }

    #[test]
    fn 去重保留首次出现的别名() {
        let mut out = ScanResult::default();
        out.hosts.push(SshHost {
            alias: "A".into(),
            ..SshHost::default()
        });
        out.hosts.push(SshHost {
            alias: "a".into(),
            ..SshHost::default()
        });
        let mut seen = HashSet::new();
        out.hosts
            .retain(|h| seen.insert(h.alias.to_ascii_lowercase()));
        assert_eq!(out.hosts.len(), 1);
    }
}
