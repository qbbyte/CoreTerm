//! 远端防火墙：读一次状态与规则。只读，不改。
//!
//! 为什么只读：`ufw enable` 在没放行 22 的时候会把用户自己的连接一起掐掉，
//! 只能去云控制台救回来。改规则交给面板或命令行，这里只负责"连着终端的时候
//! 顺手看一眼这台机器到底开没开、放行了什么"。
//!
//! 四个后端按 `ufw` → `firewalld` → `nftables` → `iptables` 的顺序挑，一个
//! `exec` 全部采完再挑，装了哪个由 `command -v` 判断，互不影响。
//!
//! 三个真实限制，都反映到返回体而不是假装没有：
//!
//! - **ufw 要 root**。非 root 下 `ufw status` 只打印 "You need to be root"，
//!   这时 `needRoot` 置位、界面提示一句，不是"没有规则"。
//! - **firewalld 不用 root**。只读查询走 D-Bus，普通用户能读，这是它和 ufw
//!   最实际的区别。
//! - **后端不止一个**。ufw 的规则最终也落在 iptables 链里，所以除了主后端
//!   还要数一遍裸 iptables 直连规则（`rawRules`），而不是报一个就把别的藏掉。

use serde::Serialize;

use crate::config::FIREWALL_TIMEOUT;
use crate::domain::ssh::{exec_privileged, SshState};
use crate::error::AppResult;

/// 每个后端最多读多少行。生产机的 `nft list ruleset` 上千行很常见，不截断
/// 会撞上 `MAX_EXEC_BYTES`，界面上看起来像命令失败而不是"规则很多"。
const LINE_LIMIT: usize = 160;

/// 一条命令采完四个后端，`@名字` 分段，与资源采样、系统识别同一套做法。
const PROBE_CMD: &str = concat!(
    "echo '@bin'; command -v ufw firewall-cmd nft iptables 2>/dev/null; ",
    "echo '@ufw'; ufw status verbose 2>&1 | head -n 160; ",
    "echo '@fwd'; firewall-cmd --state 2>&1; ",
    "firewall-cmd --get-default-zone 2>&1; ",
    "firewall-cmd --list-all 2>&1 | head -n 160; ",
    "echo '@nft'; nft list ruleset 2>&1 | head -n 160; ",
    "echo '@ipt'; iptables -S 2>&1 | head -n 160; ",
    "echo '@end'"
);

/// 一条规则。四个后端的写法差别很大，这里只收敛出界面能对齐的几列，
/// 原文留在 `comment` 里，所以没有信息被丢掉。
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FirewallRule {
    /// `allow` / `deny` / `reject` / `limit` / `drop` / `log`
    pub action: String,
    /// 端口、端口段、服务名（`ssh`、`Nginx Full`），或 nft/iptables 的原始表达式
    pub target: String,
    /// `tcp` / `udp` / `any`
    pub proto: String,
    /// 来源：`Anywhere`、网段；拿不到时为空
    pub from: String,
    /// firewalld 的区域名，其余后端为空
    pub zone: String,
    /// 原始行（ufw 的注释、firewalld 的 rich rule、nft 的表达式）
    pub comment: String,
}

/// 一次探测的结果。
#[derive(Serialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct FirewallStatus {
    /// 生效的后端：`ufw` / `firewalld` / `nftables` / `iptables` / `none`
    pub backend: String,
    /// 远端装了哪些（`command -v` 的结果），装了一堆但都没开也说得清
    pub installed: Vec<String>,
    pub active: bool,
    /// 入方向默认策略：`deny` / `allow` / `reject` / `drop`
    pub default_incoming: String,
    pub default_outgoing: String,
    pub default_zone: String,
    pub rules: Vec<FirewallRule>,
    /// 装了但没权限读
    pub need_root: bool,
    /// 规则条数达到上限，只显示了前一部分
    pub truncated: bool,
    /// 拿不到数据时的原因
    pub error: String,
    /// 主后端之外还有多少条裸 iptables 直连规则（不含各管理器自己生成的）
    pub raw_rules: usize,
    /// 给界面用的一句话结论
    pub note: String,
}

/// 一个后端的解析结果。挑哪个交给 [`pick`]。
struct Engine {
    backend: &'static str,
    active: bool,
    incoming: String,
    outgoing: String,
    zone: String,
    rules: Vec<FirewallRule>,
    need_root: bool,
    truncated: bool,
    error: String,
}

impl Engine {
    fn empty(backend: &'static str) -> Self {
        Self {
            backend,
            active: false,
            incoming: String::new(),
            outgoing: String::new(),
            zone: String::new(),
            rules: Vec::new(),
            need_root: false,
            truncated: false,
            error: String::new(),
        }
    }

    fn root(backend: &'static str) -> Self {
        Self {
            need_root: true,
            error: format!("{backend} 的规则需要 root 权限才能读取"),
            ..Self::empty(backend)
        }
    }
}

/// 探一次。
///
/// `sudo` 是用户在端口页里临时填的口令（只在这台机器的这次运行里）：给了就以
/// root 跑同一段探测脚本，ufw / nftables / iptables 都能读到真规则。没给就按
/// 登录用户跑，`need_root` 照旧如实置位 —— 这条路径不假装"没权限"等于"没规则"。
///
/// # Errors
///
/// 会话已断开、通道打不开、sudo 口令错，或超过 [`FIREWALL_TIMEOUT`] 没有收完。
pub(crate) async fn status(
    state: &SshState,
    id: &str,
    sudo: Option<&str>,
) -> AppResult<FirewallStatus> {
    let text = exec_privileged(state, id, PROBE_CMD, sudo, FIREWALL_TIMEOUT).await?;
    Ok(parse(&text))
}

fn parse(text: &str) -> FirewallStatus {
    let mut bin: Vec<String> = Vec::new();
    let mut ufw: Vec<String> = Vec::new();
    let mut fwd: Vec<String> = Vec::new();
    let mut nft: Vec<String> = Vec::new();
    let mut ipt: Vec<String> = Vec::new();
    let mut section = "";

    for line in text.lines() {
        if let Some(key) = line.strip_prefix('@') {
            section = key.trim();
            continue;
        }
        let owned = line.to_string();
        match section {
            "bin" => bin.push(owned),
            "ufw" => ufw.push(owned),
            "fwd" => fwd.push(owned),
            "nft" => nft.push(owned),
            "ipt" => ipt.push(owned),
            _ => {}
        }
    }

    let installed = bin
        .iter()
        .filter_map(|l| binary_name(l))
        .collect::<Vec<_>>();

    let ufw = ufw_engine(&ufw);
    let fwd = fwd_engine(&fwd);
    let nft = nft_engine(&nft);
    let ipt = ipt_engine(&ipt);

    pick(installed, ufw, fwd, nft, ipt)
}

/// `command -v` 的一行 → 后端名。路径里带版本后缀（`iptables-legacy`）也算 iptables。
fn binary_name(line: &str) -> Option<String> {
    let path = line.trim();
    if path.is_empty() {
        return None;
    }
    let base = path.rsplit('/').next().unwrap_or(path);
    let name = if base.contains("firewall-cmd") {
        "firewalld"
    } else if base.contains("ufw") {
        "ufw"
    } else if base == "nft" {
        "nftables"
    } else if base.contains("iptables") {
        "iptables"
    } else {
        return None;
    };
    Some(name.to_string())
}

// ---------------------------------------------------------------- ufw

fn ufw_engine(lines: &[String]) -> Option<Engine> {
    let joined = lines.join("\n");
    if joined.trim().is_empty() {
        return None;
    }
    let lower = joined.to_lowercase();
    if lower.contains("command not found") {
        return None;
    }
    // 非 root 时 ufw 连 Status 都不打印，只有这一句
    if lower.contains("you need to be root") || lower.contains("permission denied") {
        return Some(Engine::root("ufw"));
    }

    let mut eng = Engine::empty("ufw");
    let mut in_table = false;
    let mut seen = 0usize;

    for line in lines {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        if let Some(rest) = t.strip_prefix("Status:") {
            eng.active = rest.trim().eq_ignore_ascii_case("active");
            continue;
        }
        if let Some(rest) = t.strip_prefix("Default:") {
            // `deny (incoming), allow (outgoing), disabled (routed)`
            for part in rest.split(',') {
                let word = part
                    .split_whitespace()
                    .next()
                    .unwrap_or_default()
                    .to_lowercase();
                if part.contains("(incoming)") {
                    eng.incoming = word;
                } else if part.contains("(outgoing)") {
                    eng.outgoing = word;
                }
            }
            continue;
        }
        // 表头：`To   Action   From` 或 `--   ------   ----`
        if t.starts_with("To ") || t.starts_with("--") {
            in_table = true;
            continue;
        }
        if !in_table {
            continue; // Logging / New profiles 之类的头部
        }
        seen += 1;
        if let Some(rule) = ufw_rule(t) {
            eng.rules.push(rule);
        }
    }

    eng.truncated = seen >= LINE_LIMIT;
    eng.rules = merge_v6(eng.rules);
    Some(eng)
}

/// `ufw status verbose` 的一行：
///
/// ```text
/// 22/tcp                     ALLOW IN    Anywhere                   # OpenSSH
/// 80,443/tcp                 ALLOW IN    Anywhere
/// Nginx Full                 ALLOW IN    Anywhere
/// 8080                       ALLOW IN    192.168.1.0/24
/// 22/tcp (v6)                ALLOW IN    Anywhere (v6)
/// ```
///
/// 三列靠**两个以上空格**对齐，按连续空格切比按固定列宽稳。
fn ufw_rule(line: &str) -> Option<FirewallRule> {
    let parts = wide_split(line);
    if parts.len() < 3 {
        return None;
    }

    let mut target = parts[0].replace(" (v6)", "");
    let act_raw = parts[1];
    let mut from = parts[2..].join(" ").replace(" (v6)", "");

    let mut comment = String::new();
    if let Some(idx) = from.find('#') {
        comment = from[idx + 1..].trim().to_string();
        from = from[..idx].trim().to_string();
    }

    let mut words = act_raw.split_whitespace();
    let action = match words.next().unwrap_or_default().to_uppercase().as_str() {
        "ALLOW" => "allow",
        "DENY" => "deny",
        "REJECT" => "reject",
        "LIMIT" => "limit",
        _ => return None,
    };
    // IN / FWD / OUT：转发与出方向也列出来，靠 comment 交代清楚
    if let Some(dir) = words.next() {
        if !dir.eq_ignore_ascii_case("IN") {
            comment = format!("{dir} 方向").trim_end().to_string();
        }
    }

    let proto = match target.split_once('/') {
        Some((_, p)) => p.to_string(),
        None => "any".to_string(),
    };
    target = target.trim().to_string();

    Some(FirewallRule {
        action: action.to_string(),
        target,
        proto,
        from,
        zone: String::new(),
        comment,
    })
}

/// 按两个以上空格切列，单个空格留在列内（`Nginx Full`、`Anywhere (v6)`）。
fn wide_split(s: &str) -> Vec<&str> {
    let bytes = s.as_bytes();
    let mut out = Vec::new();
    let mut start = 0usize;
    let mut i = 0usize;

    while i < bytes.len() {
        if bytes[i] == b' ' && bytes.get(i + 1) == Some(&b' ') {
            if i > start {
                out.push(s[start..i].trim_end());
            }
            while i < bytes.len() && bytes[i] == b' ' {
                i += 1;
            }
            start = i;
        } else {
            i += 1;
        }
    }
    if start < s.len() {
        out.push(s[start..].trim_end());
    }
    out
}

/// ufw 把 IPv4 与 IPv6 各列一条，同一条规则只留一份。
fn merge_v6(list: Vec<FirewallRule>) -> Vec<FirewallRule> {
    let mut out: Vec<FirewallRule> = Vec::with_capacity(list.len());
    for rule in list {
        let dup = out
            .iter()
            .any(|o| o.target == rule.target && o.action == rule.action && o.from == rule.from);
        if !dup {
            out.push(rule);
        }
    }
    out
}

// ---------------------------------------------------------------- firewalld

fn fwd_engine(lines: &[String]) -> Option<Engine> {
    let joined = lines.join("\n");
    if joined.trim().is_empty() {
        return None;
    }
    let lower = joined.to_lowercase();
    if lower.contains("command not found") {
        return None;
    }

    let mut eng = Engine::empty("firewalld");
    eng.active = lines.iter().any(|l| l.trim() == "running");
    if !eng.active {
        eng.error = String::from("firewalld 未运行");
        return Some(eng);
    }

    // 区域名在 `target:` 的上一行：`public (active)`
    let mut start = 0usize;
    for (i, l) in lines.iter().enumerate() {
        if l.starts_with(' ') && l.trim_start().starts_with("target:") {
            start = i;
            if i > 0 {
                eng.zone = lines[i - 1]
                    .split_whitespace()
                    .next()
                    .unwrap_or_default()
                    .to_string();
            }
            break;
        }
    }

    let mut mode = "";
    let mut seen = 0usize;
    for line in &lines[start..] {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        if let Some((key, value)) = t.split_once(':') {
            mode = match key.trim() {
                "services" => "service",
                "ports" => "port",
                "protocols" => "protocol",
                "source-ports" => "source-port",
                "rich rules" => "rich",
                _ => "",
            };
            if mode.is_empty() {
                continue;
            }
            for word in value.split_whitespace() {
                seen += 1;
                eng.rules.push(FirewallRule {
                    action: "allow".to_string(),
                    target: word.to_string(),
                    proto: proto_of(word),
                    from: String::from("Anywhere"),
                    zone: eng.zone.clone(),
                    comment: format!("{mode}：{word}"),
                });
            }
            continue;
        }
        // rich rule 跟在 `rich rules:` 后面，缩进更深
        if mode == "rich" && t.starts_with("rule ") {
            seen += 1;
            eng.rules.push(fwd_rich(t, &eng.zone));
        }
    }

    eng.truncated = seen >= LINE_LIMIT;
    Some(eng)
}

/// `rule family="ipv4" source address="10.0.0.0/8" port port="5432" protocol="tcp" accept`
///
/// rich rule 的语法比这一行长得多的都有（icmp-block、forward-port、limit…），
/// 这里只认端口/服务/来源和最后一个动作，认不出的照原样塞进 `comment`。
fn fwd_rich(line: &str, zone: &str) -> FirewallRule {
    let action = match line.split_whitespace().last().unwrap_or_default() {
        "accept" => "allow",
        "drop" => "drop",
        "reject" => "reject",
        _ => "rich",
    };
    let target = attr(line, "port")
        .or_else(|| attr(line, "service"))
        .unwrap_or_else(|| String::from("—"));
    let proto = attr(line, "protocol").unwrap_or_else(|| "any".to_string());
    let from = attr(line, "address").unwrap_or_else(|| String::from("Anywhere"));

    FirewallRule {
        action: action.to_string(),
        proto,
        target,
        from,
        zone: zone.to_string(),
        comment: line.to_string(),
    }
}

/// 取 `name="value"` 里的值。
fn attr(line: &str, name: &str) -> Option<String> {
    let needle = format!("{name}=\"");
    let idx = line.find(&needle)?;
    let rest = &line[idx + needle.len()..];
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

/// `8080/tcp` → tcp；纯端口或服务名 → any。
fn proto_of(target: &str) -> String {
    match target.split_once('/') {
        Some((_, p)) => p.to_string(),
        None => "any".to_string(),
    }
}

// ---------------------------------------------------------------- nftables

fn nft_engine(lines: &[String]) -> Option<Engine> {
    let joined = lines.join("\n");
    if joined.trim().is_empty() {
        return None;
    }
    let lower = joined.to_lowercase();
    if lower.contains("command not found") {
        return None;
    }
    if lower.contains("operation not permitted") || lower.contains("permission denied") {
        return Some(Engine::root("nftables"));
    }

    let mut eng = Engine::empty("nftables");
    let mut chain = String::new();
    let mut seen = 0usize;

    for line in lines {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        if let Some(rest) = t.strip_prefix("chain ") {
            chain = rest.trim_end_matches('{').trim().to_string();
            continue;
        }
        if t == "}" {
            chain.clear();
            continue;
        }
        // `type filter hook input priority filter; policy drop;`
        // 只认 input 链的策略：output 链那句 policy accept 不能覆盖入方向
        if t.starts_with("type ") {
            if chain.contains("input") {
                if let Some(idx) = t.find("policy ") {
                    let rest = &t[idx + 7..];
                    eng.incoming = rest.trim_end_matches(';').trim().to_string();
                    eng.active = true;
                }
            }
            continue;
        }
        if !chain.contains("input") {
            continue;
        }
        seen += 1;
        eng.rules.push(nft_rule(t, &chain));
        eng.active = true;
    }

    eng.truncated = seen >= LINE_LIMIT;
    Some(eng)
}

/// nft 的规则是表达式，没有"列"。动作取最后一个词，端口/来源能认就认，
/// 认不全的整行留在 `comment` 里 —— 至少用户看得见原文。
fn nft_rule(line: &str, chain: &str) -> FirewallRule {
    let toks: Vec<&str> = line.split_whitespace().collect();
    let last = toks.last().copied().unwrap_or_default();

    let action = match last {
        "accept" => "allow",
        "drop" => "drop",
        "reject" => "reject",
        "return" => "return",
        _ => "",
    };

    let mut proto = "any".to_string();
    let mut target = String::new();
    let mut from = String::new();
    let mut i = 0usize;

    while i < toks.len() {
        match toks[i] {
            "tcp" | "udp" | "sctp" => proto = toks[i].to_string(),
            "dport" | "dports" => {
                // `dport 22` 与 `dport { 80, 443 }` 都要收：一直收到判定词或下一个匹配项
                let mut j = i + 1;
                let mut vals: Vec<&str> = Vec::new();
                while j < toks.len() && !is_rule_kw(toks[j]) {
                    vals.push(toks[j]);
                    j += 1;
                }
                target = vals
                    .join(" ")
                    .trim_matches(|c| c == '{' || c == '}' || c == ' ')
                    .to_string();
                i = j.saturating_sub(1);
            }
            "saddr" => {
                let value = toks.get(i + 1).copied().unwrap_or_default();
                from = value.trim_matches(|c| c == '{' || c == '}').to_string();
                i += 1;
            }
            _ => {}
        }
        i += 1;
    }

    if target.is_empty() {
        target = if chain.is_empty() {
            "—".to_string()
        } else {
            format!("{chain}: any")
        };
    }

    FirewallRule {
        action: if action.is_empty() {
            "rule".to_string()
        } else {
            action.to_string()
        },
        target,
        proto,
        from,
        zone: String::new(),
        comment: line.to_string(),
    }
}

// ---------------------------------------------------------------- iptables

/// nft 表达式里的"下一个部分开始了"：判定词或其它匹配项。
fn is_rule_kw(t: &str) -> bool {
    matches!(
        t,
        "accept"
            | "drop"
            | "reject"
            | "return"
            | "jump"
            | "goto"
            | "counter"
            | "comment"
            | "log"
            | "limit"
            | "ct"
            | "meta"
            | "iif"
            | "oif"
            | "iifname"
            | "oifname"
            | "saddr"
            | "daddr"
            | "sport"
            | "tcp"
            | "udp"
            | "sctp"
    )
}

fn ipt_engine(lines: &[String]) -> Option<Engine> {
    let joined = lines.join("\n");
    if joined.trim().is_empty() {
        return None;
    }
    let lower = joined.to_lowercase();
    if lower.contains("command not found") {
        return None;
    }
    // `iptables v1.8.7 (legacy): can't initialize iptables table ... Permission denied`
    if lower.contains("permission denied")
        || lower.contains("you must be root")
        || lower.contains("can't initialize")
    {
        return Some(Engine::root("iptables"));
    }

    let mut eng = Engine::empty("iptables");
    let mut seen = 0usize;

    for line in lines {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("-P ") {
            // `-P INPUT ACCEPT`
            let mut parts = rest.split_whitespace();
            let chain = parts.next().unwrap_or_default();
            let policy = parts.next().unwrap_or("ACCEPT").to_lowercase();
            match chain {
                "INPUT" => {
                    eng.active = policy != "accept";
                    eng.incoming = policy;
                }
                "OUTPUT" => eng.outgoing = policy,
                _ => {}
            }
            continue;
        }
        if !t.starts_with("-A INPUT ") {
            continue;
        }
        // 各管理器自己生成的跳转不是用户的意图：ufw / fail2ban / k8s / docker
        if let Some(jump) = jump_of(t) {
            if is_managed(&jump) {
                continue;
            }
        }
        seen += 1;
        eng.rules.push(ipt_rule(t));
        eng.active = true;
    }

    eng.truncated = seen >= LINE_LIMIT;
    Some(eng)
}

fn jump_of(rule: &str) -> Option<String> {
    let toks: Vec<&str> = rule.split_whitespace().collect();
    let idx = toks.iter().position(|t| *t == "-j" || *t == "--jump")?;
    toks.get(idx + 1).map(|s| (*s).to_string())
}

fn is_managed(chain: &str) -> bool {
    const PREFIXES: [&str; 8] = [
        "ufw-", "f2b-", "KUBE-", "DOCKER", "LIBVIRT", "cni-", "cali-", "TS-",
    ];
    PREFIXES.iter().any(|p| chain.starts_with(p))
}

/// `-A INPUT -p tcp -m tcp --dport 22 -j ACCEPT`
fn ipt_rule(line: &str) -> FirewallRule {
    let toks: Vec<&str> = line.split_whitespace().collect();
    let mut action = String::from("rule");
    let mut proto = String::from("any");
    let mut target = String::new();
    let mut from = String::new();
    let mut comment = String::new();
    let mut i = 0usize;

    while i < toks.len() {
        let next = toks.get(i + 1).copied().unwrap_or_default();
        match toks[i] {
            "-p" | "--protocol" => {
                proto = next.to_string();
                i += 2;
            }
            "--dport" | "--dports" | "--destination-port" => {
                target = next.to_string();
                i += 2;
            }
            "-s" | "--source" => {
                from = next.to_string();
                i += 2;
            }
            "-j" | "--jump" => {
                action = match next.to_uppercase().as_str() {
                    "ACCEPT" => "allow",
                    "DROP" => "drop",
                    "REJECT" => "reject",
                    "LOG" => "log",
                    _ => "jump",
                }
                .to_string();
                i += 2;
            }
            "--comment" => {
                comment = next.trim_matches('"').to_string();
                i += 2;
            }
            _ => i += 1,
        }
    }

    if from.is_empty() {
        from = String::from("Anywhere");
    }
    if target.is_empty() {
        target = String::from("any");
    }

    FirewallRule {
        action,
        target,
        proto,
        from,
        zone: String::new(),
        comment,
    }
}

// ---------------------------------------------------------------- 挑后端

/// 挑顺序：**先看谁在生效**，都没有生效的才报"装了但没开"。
///
/// 只看"装了哪个"会在装了 Docker 的 Ubuntu 上把 ufw（未启用）报成主后端，
/// 而实际挡流量的是别的东西 —— 反过来，用户看到的也是"防火墙没开"这个真事实。
fn pick(
    installed: Vec<String>,
    ufw: Option<Engine>,
    fwd: Option<Engine>,
    nft: Option<Engine>,
    ipt: Option<Engine>,
) -> FirewallStatus {
    // 入参顺序就是优先级：ufw → firewalld → nftables → iptables
    let mut list: Vec<Engine> = [ufw, fwd, nft, ipt].into_iter().flatten().collect();
    let raw_rules = list
        .iter()
        .find(|e| e.backend == "iptables")
        .map_or(0, |e| e.rules.len());

    // 先找第一个生效的；都没有生效的，就报第一顺位装上的
    let idx = list.iter().position(|e| e.active).or({
        if list.is_empty() {
            None
        } else {
            Some(0)
        }
    });

    let Some(idx) = idx else {
        return FirewallStatus {
            backend: "none".to_string(),
            installed,
            active: false,
            default_incoming: String::new(),
            default_outgoing: String::new(),
            default_zone: String::new(),
            rules: Vec::new(),
            need_root: false,
            truncated: false,
            error: String::new(),
            raw_rules: 0,
            note: String::from("远端没有 ufw / firewalld / nftables / iptables"),
        };
    };

    let eng = list.remove(idx);

    let note = if eng.need_root {
        eng.error.clone()
    } else if eng.active {
        let policy = if eng.incoming.is_empty() {
            String::new()
        } else {
            format!("，入方向默认 {}", eng.incoming)
        };
        format!("{} 已启用{policy}", eng.backend)
    } else if eng.backend == "firewalld" {
        String::from("firewalld 未运行")
    } else {
        format!("{} 已安装但未启用", eng.backend)
    };

    let note = if eng.backend != "iptables" && raw_rules > 0 {
        format!("{note}；另有 {raw_rules} 条 iptables 直连规则")
    } else {
        note
    };

    FirewallStatus {
        backend: eng.backend.to_string(),
        installed,
        active: eng.active,
        default_incoming: eng.incoming,
        default_outgoing: eng.outgoing,
        default_zone: eng.zone,
        rules: eng.rules,
        need_root: eng.need_root,
        truncated: eng.truncated,
        error: eng.error,
        raw_rules,
        note,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(text: &str) -> FirewallStatus {
        parse(text)
    }

    const UFW_ACTIVE: &str = "@bin
/usr/sbin/ufw
/usr/sbin/iptables
@ufw
Status: active
Logging: on (low)
Default: deny (incoming), allow (outgoing), disabled (routed)
New profiles: skip

To                         Action      From
--                         ------      ----
22/tcp                     ALLOW IN    Anywhere                   # OpenSSH
80,443/tcp                 ALLOW IN    Anywhere
Nginx Full                 ALLOW IN    Anywhere
8080                       ALLOW IN    192.168.1.0/24
22/tcp (v6)                ALLOW IN    Anywhere (v6)
@fwd
@nft
@ipt
-P INPUT ACCEPT
-P FORWARD DROP
-P OUTPUT ACCEPT
-A INPUT -j ufw-before-input
-A INPUT -p tcp --dport 9000 -j ACCEPT
@end
";

    #[test]
    fn parses_ufw_with_defaults_and_rules() {
        let got = run(UFW_ACTIVE);
        assert_eq!(got.backend, "ufw");
        assert!(got.active);
        assert_eq!(got.default_incoming, "deny");
        assert_eq!(got.default_outgoing, "allow");
        // 22 的 v4 与 v6 合成一条；8080 单独一条
        assert_eq!(got.rules.len(), 4);
        assert_eq!(got.rules[0].target, "22/tcp");
        assert_eq!(got.rules[0].action, "allow");
        assert_eq!(got.rules[0].proto, "tcp");
        assert_eq!(got.rules[0].from, "Anywhere");
        assert_eq!(got.rules[0].comment, "OpenSSH");
        assert_eq!(got.rules[2].target, "Nginx Full");
        assert_eq!(got.rules[2].proto, "any");
        assert_eq!(got.rules[3].from, "192.168.1.0/24");
        // 裸 iptables：ufw 生成的跳转不算，剩下 1 条
        assert_eq!(got.raw_rules, 1);
        assert!(got.note.contains("1 条 iptables"));
    }

    #[test]
    fn ufw_needs_root() {
        let got =
            run("@bin\n/usr/sbin/ufw\n@ufw\nERROR: You need to be root to run this script\n@end\n");
        assert_eq!(got.backend, "ufw");
        assert!(got.need_root);
        assert!(!got.active);
        assert!(got.error.contains("root"));
    }

    #[test]
    fn firewalld_reads_without_root() {
        let text = "@bin
/usr/bin/firewall-cmd
@fwd
running
public
public (active)
  target: default
  icmp-block-inversion: no
  interfaces: eth0
  sources:
  services: dhcpv6-client ssh
  ports: 8080/tcp 3306/tcp
  protocols: gre
  masquerade: no
  rich rules:
	rule family=\"ipv4\" source address=\"10.0.0.0/8\" port port=\"5432\" protocol=\"tcp\" accept
@end
";
        let got = run(text);
        assert_eq!(got.backend, "firewalld");
        assert!(got.active);
        assert_eq!(got.default_zone, "public");
        // 2 个服务 + 2 个端口 + 1 个协议 + 1 条 rich
        assert_eq!(got.rules.len(), 6);
        assert_eq!(got.rules[0].target, "dhcpv6-client");
        assert_eq!(got.rules[1].target, "ssh");
        assert_eq!(got.rules[2].proto, "tcp");
        let rich = got.rules.last().unwrap();
        assert_eq!(rich.action, "allow");
        assert_eq!(rich.target, "5432");
        assert_eq!(rich.from, "10.0.0.0/8");
        assert_eq!(rich.zone, "public");
    }

    #[test]
    fn nftables_needs_root_and_parses_rules() {
        let denied = run("@bin\n/usr/sbin/nft\n@nft\nError: Could not process rule: Operation not permitted\n@end\n");
        assert_eq!(denied.backend, "nftables");
        assert!(denied.need_root);

        let text = "@bin
/usr/sbin/nft
@nft
table inet filter {
	chain input {
		type filter hook input priority filter; policy drop;
		ct state established,related accept
		tcp dport 22 accept
		tcp dport { 80, 443 } accept
		ip saddr 10.0.0.0/8 tcp dport 3306 accept
	}
	chain output {
		type filter hook output priority filter; policy accept;
	}
}
@end
";
        let got = run(text);
        assert_eq!(got.backend, "nftables");
        assert!(got.active);
        assert_eq!(got.default_incoming, "drop");
        assert_eq!(got.rules.len(), 4);
        assert_eq!(got.rules[1].target, "22");
        assert_eq!(got.rules[1].proto, "tcp");
        assert_eq!(got.rules[1].action, "allow");
        assert_eq!(got.rules[3].from, "10.0.0.0/8");
        assert_eq!(got.rules[3].target, "3306");
    }

    #[test]
    fn iptables_filters_manager_chains() {
        let text = "@bin
/usr/sbin/iptables
@ipt
-P INPUT DROP
-P FORWARD DROP
-P OUTPUT ACCEPT
-N DOCKER
-A INPUT -j KUBE-FIREWALL
-A INPUT -j f2b-sshd
-A INPUT -p tcp -m tcp --dport 22 -j ACCEPT
-A INPUT -s 203.0.113.7 -j DROP
-A FORWARD -j DOCKER-USER
@end
";
        let got = run(text);
        assert_eq!(got.backend, "iptables");
        assert!(got.active);
        assert_eq!(got.default_incoming, "drop");
        assert_eq!(got.rules.len(), 2);
        assert_eq!(got.rules[0].target, "22");
        assert_eq!(got.rules[0].action, "allow");
        assert_eq!(got.rules[1].action, "drop");
        assert_eq!(got.rules[1].from, "203.0.113.7");
    }

    #[test]
    fn reports_nothing_installed() {
        let got = run("@bin\n@ufw\nsh: ufw: command not found\n@fwd\n@nft\n@ipt\n@end\n");
        assert_eq!(got.backend, "none");
        assert!(got.installed.is_empty());
        assert!(got.rules.is_empty());
        assert!(!got.need_root);
    }

    #[test]
    fn inactive_ufw_wins_over_bare_iptables() {
        let text = "@bin
/usr/sbin/ufw
/usr/sbin/iptables
@ufw
Status: inactive
@ipt
-P INPUT ACCEPT
-P FORWARD DROP
-P OUTPUT ACCEPT
@end
";
        let got = run(text);
        assert_eq!(got.backend, "ufw");
        assert!(!got.active);
        assert_eq!(got.note, "ufw 已安装但未启用");
    }
}
