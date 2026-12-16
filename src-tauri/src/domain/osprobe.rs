//! 远端系统识别：连上之后跑一次，把发行版归纳成一个图标族。
//!
//! 只做一件事——读 `/etc/os-release` 与 `uname -s`，把结果收敛成有限几个族名
//! （`ubuntu` / `debian` / `redhat` / `arch` / `alpine` / `suse` / `macos` / `bsd` /
//! `linux` / `unknown`）。前端按族名选图标，不认具体版本：Ubuntu 24.04 与 20.04
//! 画同一个圈，比"每个版本一套图"现实得多。
//!
//! 走会话已有的连接开一条 `exec`，不在远端装任何东西，失败也不影响连接本身。

use crate::config::OS_PROBE_TIMEOUT;
use crate::domain::ssh::{exec_collect, SshState};
use crate::error::AppResult;
use serde::Serialize;

/// 两次采样之间用 `@名字` 分段，与资源采样同一套做法：不依赖行号，也不要求远端有 `awk`。
///
/// `@rel` / `@mark` 是给没有 `os-release` 的老系统与极简系统兜底的：CentOS 6 只有
/// `/etc/redhat-release`，Alpine 的老版本只有 `/etc/alpine-release`，scratch 之类
/// 可能一个都没有（那就只能按内核名归到 `linux`）。
const PROBE_CMD: &str = concat!(
    "echo '@osr'; cat /etc/os-release 2>/dev/null; ",
    "echo '@rel'; ",
    "cat /etc/redhat-release 2>/dev/null; ",
    "cat /etc/centos-release 2>/dev/null; ",
    "cat /etc/system-release 2>/dev/null; ",
    "echo '@mark'; ",
    "for f in /etc/alpine-release /etc/arch-release /etc/gentoo-release /etc/debian_version; ",
    "do [ -e \"$f\" ] && echo \"$f\"; done; ",
    "echo '@uname'; uname -s 2>/dev/null; ",
    "echo '@end'"
);

/// 识别结果。`family` 决定兜底图标族，`distro` 是 `os-release` 里的原始 `ID`
/// （`centos` 与 `fedora` 同族但品牌图标不同），`name` 原样展示。
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct OsInfo {
    pub family: String,
    pub distro: String,
    pub name: String,
}

/// 识别一次。
///
/// # Errors
///
/// 会话已断开、通道打不开，或超过 [`OS_PROBE_TIMEOUT`] 没有回包。
pub(crate) async fn probe(state: &SshState, id: &str) -> AppResult<OsInfo> {
    let text = exec_collect(state, id, PROBE_CMD, OS_PROBE_TIMEOUT).await?;
    Ok(parse(&text))
}

/// 解析命令输出。拿不到任何线索时返回 `unknown`，由前端退回通用图标。
fn parse(text: &str) -> OsInfo {
    let mut section = "";
    let mut id = String::new();
    let mut like = String::new();
    let mut pretty = String::new();
    let mut uname = String::new();
    let mut rel = String::new();
    let mut marks: Vec<String> = Vec::new();

    for line in text.lines() {
        if let Some(key) = line.strip_prefix('@') {
            section = key.trim();
            continue;
        }
        match section {
            "osr" => {
                let Some((k, v)) = line.split_once('=') else {
                    continue;
                };
                let v = unquote(v);
                match k.trim() {
                    "ID" => id = v.to_lowercase(),
                    "ID_LIKE" => like = v.to_lowercase(),
                    "PRETTY_NAME" => pretty = v,
                    _ => {}
                }
            }
            "uname" => uname = line.trim().to_string(),
            "rel" => {
                let t = line.trim();
                // 三个文件可能同时存在（CentOS 的 centos-release 就是 redhat-release 的副本）
                if !t.is_empty() && rel.is_empty() {
                    rel = t.to_string();
                }
            }
            "mark" => {
                let t = line.trim();
                if !t.is_empty() {
                    marks.push(t.to_string());
                }
            }
            _ => {}
        }
    }

    // `os-release` 缺失时（老系统 / 极简系统）用标记文件与 release 文案兜底
    if id.is_empty() {
        if let Some(guess) = guess_distro(&rel, &marks) {
            id = guess;
        }
    }
    if pretty.is_empty() && !rel.is_empty() {
        pretty.clone_from(&rel);
    }

    let family = family_of(&id, &like, &uname);
    let distro = if id.is_empty() {
        match uname.as_str() {
            "Darwin" => "darwin".to_string(),
            "FreeBSD" | "OpenBSD" | "NetBSD" | "DragonFly" => "freebsd".to_string(),
            _ => String::new(),
        }
    } else {
        id.clone()
    };
    let name = if !pretty.is_empty() {
        pretty
    } else if !id.is_empty() {
        id.clone()
    } else if !uname.is_empty() {
        uname
    } else {
        String::new()
    };

    OsInfo {
        family,
        distro,
        name,
    }
}

/// 去掉 `"…"` / `'…'` 包装；`os-release` 的引号是可选的。
fn unquote(v: &str) -> String {
    let t = v.trim();
    let t = t.strip_prefix('"').unwrap_or(t);
    let t = t.strip_suffix('"').unwrap_or(t);
    let t = t.strip_prefix('\'').unwrap_or(t);
    t.strip_suffix('\'').unwrap_or(t).trim().to_string()
}

/// `os-release` 缺失时的兜底：先看标记文件（Alpine / Arch / Gentoo / Debian 各有一个
/// 只属于自己的小文件），再看 `*-release` 的文案。都对不上就返回 `None`，由调用方
/// 退回内核名 —— 认错系统比不认更糟。
fn guess_distro(rel: &str, marks: &[String]) -> Option<String> {
    let has = |suffix: &str| marks.iter().any(|m| m.ends_with(suffix));
    if has("alpine-release") {
        return Some("alpine".into());
    }
    if has("arch-release") {
        return Some("arch".into());
    }
    if has("gentoo-release") {
        return Some("gentoo".into());
    }
    if has("debian_version") {
        return Some("debian".into());
    }

    let text = rel.to_lowercase();
    if text.is_empty() {
        return None;
    }
    // 顺序有讲究：`almalinux` 里含 `alma`，`opensuse` 里含 `suse`
    for (needle, distro) in [
        ("centos", "centos"),
        ("rocky", "rocky"),
        ("almalinux", "almalinux"),
        ("alma", "almalinux"),
        ("fedora", "fedora"),
        ("red hat", "rhel"),
        ("oracle", "ol"),
        ("amazon", "amzn"),
        ("opensuse", "opensuse"),
        ("suse", "suse"),
    ] {
        if text.contains(needle) {
            return Some(distro.to_string());
        }
    }
    None
}

/// 把 `ID` / `ID_LIKE` / `uname` 归纳成一族。顺序有讲究：先看精确的发行版，
/// 再看 `ID_LIKE`（Debian 系衍生版大多只在这里露面），最后才退回内核名。
fn family_of(id: &str, like: &str, uname: &str) -> String {
    let hit = |names: &[&str]| {
        names
            .iter()
            .any(|n| id == *n || like.split_whitespace().any(|l| l == *n))
    };

    if hit(&["ubuntu", "pop", "linuxmint", "elementary", "zorin", "neon"]) {
        return "ubuntu".into();
    }
    if hit(&[
        "debian", "raspbian", "kali", "mx", "parrot", "deepin", "uos",
    ]) {
        return "debian".into();
    }
    // 帽子系：CentOS / RHEL / Rocky / Alma / Oracle / Fedora 共用一顶帽子
    if hit(&[
        "centos",
        "rhel",
        "redhat",
        "rocky",
        "almalinux",
        "ol",
        "oracle",
        "fedora",
        "amzn",
    ]) {
        return "redhat".into();
    }
    if hit(&["arch", "manjaro", "endeavouros", "cachyos"]) {
        return "arch".into();
    }
    if hit(&["alpine", "postmarketos"]) {
        return "alpine".into();
    }
    if id.starts_with("opensuse") || hit(&["suse", "sles", "sle-micro"]) {
        return "suse".into();
    }
    if hit(&["gentoo", "funtoo"]) {
        return "gentoo".into();
    }

    // 走到这里说明 os-release 给了 ID 但我们不认识，仍算「Linux」
    if !id.is_empty() {
        return "linux".into();
    }

    match uname {
        "Darwin" => "macos".into(),
        "FreeBSD" | "OpenBSD" | "NetBSD" | "DragonFly" => "bsd".into(),
        "Linux" => "linux".into(),
        _ => "unknown".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const UBUNTU: &str = "@osr
NAME=\"Ubuntu\"
ID=ubuntu
ID_LIKE=debian
PRETTY_NAME=\"Ubuntu 24.04.1 LTS\"
@uname
Linux
@end
";

    #[test]
    fn reads_pretty_name_and_family() {
        let info = parse(UBUNTU);
        assert_eq!(info.family, "ubuntu");
        assert_eq!(info.distro, "ubuntu");
        assert_eq!(info.name, "Ubuntu 24.04.1 LTS");
    }

    #[test]
    fn distro_keeps_raw_id_inside_one_family() {
        // 同族不同品牌：图标按 distro 精确取，family 只做兜底
        let info = parse("@osr\nID=rocky\nID_LIKE=\"rhel centos fedora\"\n@end\n");
        assert_eq!(info.family, "redhat");
        assert_eq!(info.distro, "rocky");
    }

    #[test]
    fn id_like_covers_derivatives() {
        // 只有 ID_LIKE 提到 debian 的衍生版也要归到 debian
        let text = "@osr\nID=linuxmint\nID_LIKE=\"ubuntu debian\"\n@end\n";
        assert_eq!(parse(text).family, "ubuntu");
    }

    #[test]
    fn hat_family_shares_one_icon() {
        for id in ["centos", "rocky", "almalinux", "fedora", "rhel"] {
            let text = format!("@osr\nID={id}\nPRETTY_NAME=\"{id} Linux\"\n@end\n");
            assert_eq!(parse(&text).family, "redhat", "{id}");
        }
    }

    #[test]
    fn unknown_id_still_counts_as_linux() {
        let text = "@osr\nID=nixos\n@end\n@uname\nLinux\n";
        let info = parse(text);
        assert_eq!(info.family, "linux");
        assert_eq!(info.name, "nixos");
    }

    #[test]
    fn falls_back_to_uname() {
        assert_eq!(parse("@uname\nDarwin\n@end\n").family, "macos");
        assert_eq!(parse("@uname\nDarwin\n@end\n").distro, "darwin");
        assert_eq!(parse("@uname\nFreeBSD\n@end\n").family, "bsd");
        assert_eq!(parse("").family, "unknown");
        assert_eq!(parse("").distro, "");
    }

    #[test]
    fn sudo_style_output_is_ignored() {
        // 远端把 `cat` 的报错写进 stdout 时不能把内容当成 ID
        let text = "@osr\ncat: /etc/os-release: No such file or directory\n@uname\nLinux\n@end\n";
        let info = parse(text);
        assert_eq!(info.family, "linux");
        assert_eq!(info.name, "Linux");
    }

    #[test]
    fn old_centos_without_os_release_uses_release_text() {
        // CentOS 6 之类只有 /etc/redhat-release，没装 os-release
        let text =
            "@rel\nCentOS release 6.10 (Final)\n@mark\n/etc/redhat-release\n@uname\nLinux\n@end\n";
        let info = parse(text);
        assert_eq!(info.family, "redhat");
        assert_eq!(info.distro, "centos");
        assert_eq!(info.name, "CentOS release 6.10 (Final)");
    }

    #[test]
    fn marker_file_identifies_distro_without_any_text() {
        let text = "@mark\n/etc/alpine-release\n@uname\nLinux\n@end\n";
        let info = parse(text);
        assert_eq!(info.family, "alpine");
        assert_eq!(info.distro, "alpine");
    }

    #[test]
    fn bare_system_falls_back_to_kernel_name() {
        // scratch / 纯 busybox：什么线索都没有，只按内核名归类
        let info = parse("@mark\n@uname\nLinux\n@end\n");
        assert_eq!(info.family, "linux");
        assert_eq!(info.distro, "");
        assert_eq!(info.name, "Linux");
    }
}
