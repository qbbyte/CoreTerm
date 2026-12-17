//! 服务器体检：一条 `exec` 采几项「该处理的事」，逐项给结论。
//!
//! 为什么值得单独一页：磁盘在监控页、端口在端口页、服务失败压根没人看。真出事
//! 之前，一个运维通常只想知道「这台现在有没有欠账」—— 失败的 unit、等着重启的
//! 内核、快满的分区、跑偏的时间。这四项都能普通用户读，都不需要 root。
//!
//! 刻意**不**做的事：
//!
//! - 不判断「该不该重启」以外的处置，也不执行任何修复：这一页只报事实。
//! - 不猜阈值以外的东西。80% / 90% 是写死的经验值，直接写在 `hint` 里，
//!   免得用户以为它懂自己的业务。
//! - `lastb`（登录失败）要 root、`needs-restarting` 只有 RHEL 系有，
//!   都不进这一版：宁可少一项，也不让一页在不同发行版上时有时无。

use serde::Serialize;

use crate::config::CHECKUP_TIMEOUT;
use crate::domain::ssh::{exec_privileged, SshState};
use crate::error::AppResult;

/// 一条系统的体检项。
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CheckItem {
    /// `units` / `reboot` / `disk` / `ntp`
    pub id: String,
    /// `ok` / `warn` / `bad` / `unknown`
    pub level: String,
    pub title: String,
    /// 具体数字或名字，一行内说得完
    pub detail: String,
    /// 出问题时怎么办（一句话）
    pub hint: String,
}

#[derive(Serialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Checkup {
    pub items: Vec<CheckItem>,
    /// warn + bad 的条数，页签角标用
    pub issues: usize,
    /// 一句话总结
    pub note: String,
}

/// 一条命令采完四项，`@名字` 分段，与端口、防火墙同一套做法。
const PROBE_CMD: &str = concat!(
    "echo '@units'; systemctl --failed --no-legend --no-pager 2>&1 | head -n 20; ",
    "echo '@reboot'; ls /run/reboot-required /var/run/reboot-required 2>/dev/null; ",
    "echo '@df'; df -P / /var /home /data 2>/dev/null | head -n 8; ",
    "echo '@ntp'; timedatectl show -p NTPSynchronized --value 2>&1 | head -n 1; ",
    "echo '@end'"
);

/// # Errors
///
/// 会话已断开、通道打不开，或超过 [`CHECKUP_TIMEOUT`] 没有收完。
pub(crate) async fn scan(state: &SshState, id: &str) -> AppResult<Checkup> {
    let text = exec_privileged(state, id, PROBE_CMD, None, CHECKUP_TIMEOUT).await?;
    Ok(parse(&text))
}

fn parse(text: &str) -> Checkup {
    let mut units: Vec<&str> = Vec::new();
    let mut reboot: Vec<&str> = Vec::new();
    let mut df: Vec<&str> = Vec::new();
    let mut ntp: Vec<&str> = Vec::new();
    let mut section = "";

    for line in text.lines() {
        if let Some(key) = line.strip_prefix('@') {
            section = key.trim();
            continue;
        }
        match section {
            "units" => units.push(line),
            "reboot" => reboot.push(line),
            "df" => df.push(line),
            "ntp" => ntp.push(line),
            _ => {}
        }
    }

    let items = vec![
        check_units(&units),
        check_reboot(&reboot),
        check_disk(&df),
        check_ntp(&ntp),
    ];
    let issues = items
        .iter()
        .filter(|i| i.level == "warn" || i.level == "bad")
        .count();

    let note = if issues == 0 {
        String::from("四项都正常")
    } else {
        format!("{issues} 项需要注意")
    };

    Checkup {
        items,
        issues,
        note,
    }
}

// ---------------------------------------------------------------- 失败的 unit

fn check_units(lines: &[&str]) -> CheckItem {
    // 命令不存在时 systemctl 会报 command not found：那说明不是 systemd 机器，
    // 说「查不到」比说「服务都正常」诚实
    let joined = lines.join("\n");
    if joined.contains("command not found") || joined.contains("System has not been booted") {
        return unknown(
            "units",
            "看不到服务状态",
            "远端没有 systemctl（非 systemd 系统）",
        );
    }

    let names: Vec<String> = lines.iter().filter_map(|l| unit_name(l)).collect();

    if names.is_empty() {
        return ok("units", "没有失败的服务", "systemctl --failed 为空");
    }

    let shown = names.iter().take(3).cloned().collect::<Vec<_>>().join("、");
    let more = if names.len() > 3 {
        format!(" 等 {} 个", names.len())
    } else {
        String::new()
    };
    item(
        "units",
        "bad",
        &format!("{} 个服务失败", names.len()),
        &format!("{shown}{more}"),
        &format!(
            "systemctl status {} 看原因；systemctl reset-failed 清掉记录",
            names[0]
        ),
    )
}

/// `● nginx.service loaded failed failed A high performance web server`
///
/// 只认能看出是 unit 的那个词，认不出就跳过整行 —— 报一个空名字比少报一条更糟。
fn unit_name(line: &str) -> Option<String> {
    line.split_whitespace()
        .map(|t| t.trim_start_matches('●'))
        .find(|t| {
            [
                ".service", ".socket", ".mount", ".timer", ".target", ".path",
            ]
            .iter()
            .any(|suffix| t.ends_with(suffix))
        })
        .map(str::to_string)
}

// ---------------------------------------------------------------- 重启

fn check_reboot(lines: &[&str]) -> CheckItem {
    let hit = lines.iter().find(|l| l.contains("reboot-required"));
    match hit {
        Some(path) => item(
            "reboot",
            "warn",
            "有更新等待重启",
            &format!("存在 {}", path.trim()),
            "挑个窗口 reboot；不重启的话内核与已升级的库还是旧的",
        ),
        None => ok("reboot", "不需要重启", "没有 reboot-required 标记"),
    }
}

// ---------------------------------------------------------------- 磁盘

fn check_disk(lines: &[&str]) -> CheckItem {
    let rows: Vec<(String, u32, u64, u64)> = lines.iter().filter_map(|l| df_row(l)).collect();
    if rows.is_empty() {
        return unknown("disk", "读不到磁盘用量", "df 没有输出");
    }

    // 挑最满的那个分区：体检要的是「最该处理的一处」，不是全部列一遍
    let (mount, pct, used, size) = rows
        .iter()
        .max_by_key(|r| r.1)
        .cloned()
        .unwrap_or_else(|| rows[0].clone());

    let detail = format!("{mount} 已用 {} / {}", human(used), human(size));
    let hint = "du -xh --max-depth=1 <目录> | sort -h 找大户；清日志先看 journalctl --disk-usage";

    let (level, title) = if pct >= 90 {
        ("bad", format!("{mount} 快满了，{pct}%"))
    } else if pct >= 80 {
        ("warn", format!("{mount} 用到 {pct}%"))
    } else {
        ("ok", format!("{mount} 占用 {pct}%"))
    };
    item("disk", level, &title, &detail, hint)
}

/// `df -P` 的一行：`/dev/sda1 41152736 1234 39000000 4% /`
///
/// 按从右往左数更稳：挂载点在前面的列里不会带空格，但 `Mounted on` 可能是 `/`。
fn df_row(line: &str) -> Option<(String, u32, u64, u64)> {
    let toks: Vec<&str> = line.split_whitespace().collect();
    if toks.len() < 6 || toks[0] == "Filesystem" {
        return None;
    }
    let pct = toks[toks.len() - 2]
        .trim_end_matches('%')
        .parse::<u32>()
        .ok()?;
    let size = toks[1].parse::<u64>().ok()?;
    let used = toks[2].parse::<u64>().ok()?;
    Some((toks[toks.len() - 1].to_string(), pct, used, size))
}

/// 1024 字节块 → 人读的大小。和监控页同一套口径（GB 保留一位）。
///
/// 允许 `as f64`：pedantic 档会把它算成精度损失，但这里要的就是量级，
/// 而且 u64 在 TB 级也远没到 f64 的有效位上限。
#[allow(clippy::cast_precision_loss)]
fn human(kb: u64) -> String {
    let gb = kb as f64 / 1024.0 / 1024.0;
    if gb >= 1024.0 {
        return format!("{:.1}T", gb / 1024.0);
    }
    if gb >= 1.0 {
        return format!("{gb:.1}G");
    }
    format!("{:.0}M", kb as f64 / 1024.0)
}

// ---------------------------------------------------------------- 时间同步

fn check_ntp(lines: &[&str]) -> CheckItem {
    let value = lines
        .iter()
        .map(|l| l.trim())
        .find(|l| !l.is_empty())
        .unwrap_or("");
    match value {
        "yes" => ok("ntp", "时间已同步", "timedatectl：NTPSynchronized=yes"),
        "no" => item(
            "ntp",
            "warn",
            "时间没在同步",
            "timedatectl：NTPSynchronized=no",
            "检查 chronyd / systemd-timesyncd 是否在跑；时间跑偏会让证书校验和日志对不上",
        ),
        _ => unknown(
            "ntp",
            "看不到时间同步状态",
            "timedatectl 不可用或输出认不出",
        ),
    }
}

// ---------------------------------------------------------------- 小工具

fn item(id: &str, level: &str, title: &str, detail: &str, hint: &str) -> CheckItem {
    CheckItem {
        id: id.to_string(),
        level: level.to_string(),
        title: title.to_string(),
        detail: detail.to_string(),
        hint: hint.to_string(),
    }
}

fn ok(id: &str, title: &str, detail: &str) -> CheckItem {
    item(id, "ok", title, detail, "")
}

fn unknown(id: &str, title: &str, detail: &str) -> CheckItem {
    item(id, "unknown", title, detail, "")
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLEAN: &str = "@units
@reboot
@df
Filesystem     1024-blocks    Used Available Capacity Mounted on
/dev/sda1         41152736 4115273  34942463      11% /
@ntp
yes
@end
";

    #[test]
    fn clean_machine_reports_no_issues() {
        let got = parse(CLEAN);
        assert_eq!(got.issues, 0);
        assert_eq!(got.note, "四项都正常");
        assert_eq!(got.items.len(), 4);
        assert!(got.items.iter().all(|i| i.level == "ok"));
        assert_eq!(got.items[2].title, "/ 占用 11%");
    }

    #[test]
    fn failed_units_are_listed_with_the_first_one() {
        let text = "@units
  ● nginx.service loaded failed failed A high performance web server
  ● backup.timer loaded failed failed nightly backup
@df
@ntp
@end
";
        let got = parse(text);
        let units = &got.items[0];
        assert_eq!(units.level, "bad");
        assert_eq!(units.title, "2 个服务失败");
        assert!(units.detail.starts_with("nginx.service、backup.timer"));
        assert!(units.hint.contains("systemctl status nginx.service"));
    }

    #[test]
    fn disk_picks_the_fullest_mount_and_grades_it() {
        let text = "@df
Filesystem     1024-blocks    Used Available Capacity Mounted on
/dev/sda1         41152736 4115273  34942463      11% /
/dev/sdb1        104857600 94371840  10485760      90% /data
@ntp
@end
";
        let got = parse(text);
        let disk = &got.items[2];
        assert_eq!(disk.level, "bad");
        assert_eq!(disk.title, "/data 快满了，90%");
        assert!(disk.detail.starts_with("/data 已用 90.0G / 100.0G"));
    }

    #[test]
    fn reboot_marker_is_a_warning_not_an_error() {
        let got = parse("@reboot\n/var/run/reboot-required\n@end\n");
        let reboot = &got.items[1];
        assert_eq!(reboot.level, "warn");
        assert_eq!(reboot.title, "有更新等待重启");
        assert!(reboot.detail.contains("/var/run/reboot-required"));
    }

    #[test]
    fn ntp_off_and_missing_tool_are_different_things() {
        let off = parse("@ntp\nno\n@end\n");
        assert_eq!(off.items[3].level, "warn");

        let missing = parse("@ntp\nsh: timedatectl: command not found\n@end\n");
        assert_eq!(missing.items[3].level, "unknown");
        assert!(missing.items[3].detail.contains("timedatectl"));

        // 非 systemd 机器：说看不到，而不是说服务都正常
        let no_systemd =
            parse("@units\nSystem has not been booted with systemd as init system\n@end\n");
        assert_eq!(no_systemd.items[0].level, "unknown");
    }
}
