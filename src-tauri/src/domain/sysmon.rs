//! 远端主机资源采样：借会话已有的连接开一条 `exec` 通道，一口气读 `/proc`。
//!
//! 三条设计约束：
//!
//! - **不新建连接、不在远端装东西**。采样走 `channel_open_session + exec`，
//!   与终端、SFTP、端口转发共用同一条 SSH 连接，远端只要是个 Linux 就能用。
//! - **按需采样**。只有资源面板打开时前端才会每 2 秒调一次，面板关掉即停，
//!   空闲时这条路径完全不产生流量。
//! - **只对 Linux 生效**。读不到 `/proc/stat` 就明确返回"不支持"，
//!   由前端显示提示，而不是拿零值假装正常。
//!
//! CPU 占用与网卡速率是**速率量**，必须靠前后两次累计值做差。为此每个会话
//! 在 `SshState` 里留一份上次样本；第一次采样没有参照，CPU 用开机以来的
//! 平均值顶上，网卡速率给 0。

use std::time::Instant;

use serde::Serialize;

use crate::config::SYSMON_TIMEOUT;
use crate::domain::ssh::{exec_collect, SshState};
use crate::error::AppResult;

/// 一条复合命令取全部指标。分节标记用 `@name`，解析时按行切段，
/// 比固定行号稳，也不依赖 `awk`/`sed` 是否存在。
///
/// `ps` 的 `--sort` 在 `BusyBox` 上不支持，失败就让它输出空，
/// 顶层进程列表缺失不影响其余指标。
const SAMPLE_CMD: &str = concat!(
    "echo '@uptime'; cat /proc/uptime 2>/dev/null; ",
    "echo '@load'; cat /proc/loadavg 2>/dev/null; ",
    "echo '@stat'; grep '^cpu' /proc/stat 2>/dev/null; ",
    "echo '@mem'; cat /proc/meminfo 2>/dev/null; ",
    "echo '@cores'; nproc 2>/dev/null || grep -c '^processor' /proc/cpuinfo 2>/dev/null; ",
    "echo '@net'; cat /proc/net/dev 2>/dev/null; ",
    "echo '@df'; df -Pk 2>/dev/null; ",
    "echo '@ps'; ps -eo pid,comm,pcpu,pmem --sort=-pcpu 2>/dev/null | head -n 6; ",
    "echo '@end'"
);

/// 单个挂载点的占用。`total` / `used` / `avail` 单位是字节（`df` 给的是 1K 块）。
#[derive(Serialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct DiskStat {
    /// 设备名，`/dev/sda1`、`overlay`、`/dev/mapper/vg-root`
    pub fs: String,
    pub mount: String,
    pub total: u64,
    pub used: u64,
    pub avail: u64,
}

/// 顶层进程。`cpu` / `mem` 是 `ps` 给的原值（百分比，一位小数）。
#[derive(Serialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ProcStat {
    pub pid: u32,
    pub name: String,
    pub cpu: f64,
    pub mem: f64,
}

/// 一次采样的完整结果，字段名统一 camelCase 给前端直用。
#[derive(Serialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SysStats {
    /// 是否能取到 Linux 的 `/proc` 指标
    pub supported: bool,
    /// 不支持时的原因，直接展示给用户
    pub reason: String,
    pub uptime_secs: u64,
    pub load: [f64; 3],
    /// CPU 占用百分比 0–100，保留一位小数
    pub cpu_pct: f64,
    /// 每个逻辑核心的占用百分比，下标即 `cpu0`、`cpu1`…
    pub core_pct: Vec<f64>,
    pub cores: u32,
    pub mem_total: u64,
    pub mem_used: u64,
    /// `MemAvailable`：应用还能拿到的量，比 free 准
    pub mem_avail: u64,
    /// page cache + buffers，平时算「可回收」的那部分
    pub mem_cached: u64,
    pub swap_total: u64,
    pub swap_used: u64,
    pub disks: Vec<DiskStat>,
    /// 网卡收发速率，字节/秒；首次采样为 0
    pub net_rx: f64,
    pub net_tx: f64,
    /// 开机以来累计收发字节数（不含回环）
    pub net_rx_total: u64,
    pub net_tx_total: u64,
    pub procs: Vec<ProcStat>,
}

/// 上次采样的累计量，用来把"计数器"换算成"速率"。
#[derive(Clone, Debug, Default)]
pub(crate) struct Prev {
    pub(crate) cpu_total: u64,
    pub(crate) cpu_idle: u64,
    pub(crate) cores: Vec<(u64, u64)>,
    pub(crate) net_rx: u64,
    pub(crate) net_tx: u64,
    pub(crate) at: Option<Instant>,
}

/// 解析中间态：全是原始累计量，换算留给 `finish`。
#[derive(Default)]
struct Raw {
    uptime: u64,
    load: [f64; 3],
    /// (总时间片, 空闲时间片)
    cpu: Option<(u64, u64)>,
    /// 每个逻辑核心的 (总时间片, 空闲时间片)，下标对齐 `cpuN`
    core_cpu: Vec<(u64, u64)>,
    cores: u32,
    mem_total: u64,
    mem_avail: u64,
    mem_free: u64,
    mem_buffers: u64,
    mem_cached: u64,
    swap_total: u64,
    swap_free: u64,
    net: (u64, u64),
    disks: Vec<DiskStat>,
    procs: Vec<ProcStat>,
}

/// 采一次样。
///
/// # Errors
///
/// 会话已断开、通道打不开、远端命令执行失败，或超过 `SYSMON_TIMEOUT` 没有回包。
pub(crate) async fn snapshot(state: &SshState, id: &str) -> AppResult<SysStats> {
    let raw_text = exec_collect(state, id, SAMPLE_CMD, SYSMON_TIMEOUT).await?;
    let raw = parse(&raw_text);
    // 取走并清空上次样本：算完再写回，天然串行，不必额外加锁
    let prev = state.take_prev_sample(id);
    let now = Instant::now();
    let (result, next) = finish(&raw, prev.as_ref(), now);
    state.set_prev_sample(id, next);
    Ok(result)
}

/// 按 `@section` 标记切段解析。
fn parse(text: &str) -> Raw {
    let mut raw = Raw::default();
    let mut section = "";

    for line in text.lines() {
        if let Some(key) = line.strip_prefix('@') {
            section = key.trim();
            continue;
        }
        match section {
            "uptime" => parse_uptime(line, &mut raw),
            "load" => parse_load(line, &mut raw),
            "stat" => parse_cpu_line(line, &mut raw),
            "mem" => parse_mem(line, &mut raw),
            "cores" => parse_cores(line, &mut raw),
            "net" => parse_net(line, &mut raw),
            "df" => parse_df(line, &mut raw),
            "ps" => parse_ps(line, &mut raw),
            _ => {}
        }
    }

    raw
}

fn parse_uptime(line: &str, raw: &mut Raw) {
    if let Some(secs) = line
        .split_whitespace()
        .next()
        .and_then(|s| s.parse::<f64>().ok())
    {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        {
            raw.uptime = secs as u64;
        }
    }
}

fn parse_load(line: &str, raw: &mut Raw) {
    let parts: Vec<f64> = line
        .split_whitespace()
        .take(3)
        .filter_map(|s| s.parse::<f64>().ok())
        .collect();
    if parts.len() == 3 {
        raw.load = [parts[0], parts[1], parts[2]];
    }
}

/// `/proc/stat` 里的 cpu 行：`cpu` 是汇总，`cpu0`…`cpuN` 是各核。
///
/// 字段顺序：user nice system idle iowait irq softirq steal guest `guest_nice`。
/// 前 8 个计入总和；guest 已在 user 里，不再重复加。
///
/// 上限 128 核，超出的不解析——面板不会展示那么多，也没必要把 payload 撑大。
const MAX_CORES: usize = 128;

fn parse_cpu_line(line: &str, raw: &mut Raw) {
    let Some(rest) = line.strip_prefix("cpu") else {
        return;
    };
    let toks: Vec<&str> = rest.split_whitespace().collect();
    let Some(first) = toks.first() else {
        return;
    };
    // `cpu0 123 …` 的 `cpu` 后面**直接**是数字；`cpu  123 …`（两个空格）是汇总行。
    // 不能只看第一个 token 能否解析成数字，汇总行的第一个时间片也是数字。
    let (idx, nums) = if rest.starts_with(|c: char| c.is_ascii_digit()) {
        (first.parse::<usize>().ok(), &toks[1..])
    } else {
        (None, &toks[..])
    };
    let vals: Vec<u64> = nums.iter().take(8).filter_map(|s| s.parse().ok()).collect();
    if vals.len() < 4 {
        return;
    }
    let total: u64 = vals.iter().sum();
    let idle = vals[3] + vals.get(4).copied().unwrap_or(0);
    match idx {
        None => raw.cpu = Some((total, idle)),
        Some(i) if i < MAX_CORES && raw.core_cpu.len() < MAX_CORES => {
            raw.core_cpu.push((total, idle));
        }
        Some(_) => {}
    }
}

fn parse_mem(line: &str, raw: &mut Raw) {
    let mut it = line.split_whitespace();
    let (Some(key), Some(value)) = (it.next(), it.next().and_then(|s| s.parse::<u64>().ok()))
    else {
        return;
    };
    let bytes = value * 1024;
    match key {
        "MemTotal:" => raw.mem_total = bytes,
        "MemAvailable:" => raw.mem_avail = bytes,
        "MemFree:" => raw.mem_free = bytes,
        "Buffers:" => raw.mem_buffers = bytes,
        "Cached:" => raw.mem_cached = bytes,
        "SwapTotal:" => raw.swap_total = bytes,
        "SwapFree:" => raw.swap_free = bytes,
        _ => {}
    }
}

fn parse_cores(line: &str, raw: &mut Raw) {
    if let Ok(n) = line.trim().parse::<u32>() {
        if n > 0 {
            raw.cores = n;
        }
    }
}

/// 冒号后共 16 个数：前 8 个是收（bytes packets errs drop fifo frame compressed
/// multicast），后 8 个是发（bytes packets ...）。收发字节分别是 index 0 和 index 8。
/// `lo` 是回环，不计入。
fn parse_net(line: &str, raw: &mut Raw) {
    let Some((iface, rest)) = line.split_once(':') else {
        return;
    };
    if iface.contains('|') || iface.trim() == "lo" {
        return;
    }
    let nums: Vec<u64> = rest
        .split_whitespace()
        .filter_map(|s| s.parse::<u64>().ok())
        .collect();
    if nums.len() >= 9 {
        raw.net.0 += nums[0];
        raw.net.1 += nums[8];
    }
}

/// `df` 里要跳过的伪文件系统：每台机器都有十几个，全列出来没有意义。
const SKIP_FS: [&str; 5] = ["tmpfs", "devtmpfs", "shm", "squashfs", "udev"];

/// 最多展示几个挂载点。分区多的机器会刷出一长串 `/var/lib/docker/overlay2/…`，
/// 取前 8 个够看，再多就得在面板里滚动，还不如留给进程表。
const MAX_DISKS: usize = 8;

/// `df -Pk` 固定 6 列：文件系统、1K 块总数、已用、可用、使用率、挂载点。
///
/// `overlay` 不过滤——容器里根就是它。同一个设备挂多次（bind mount）会重复，
/// 靠挂载点去重。
fn parse_df(line: &str, raw: &mut Raw) {
    if line.starts_with("Filesystem") {
        return;
    }
    let parts: Vec<&str> = line.split_whitespace().collect();
    if parts.len() < 6 || raw.disks.len() >= MAX_DISKS {
        return;
    }
    if SKIP_FS.iter().any(|s| parts[0].starts_with(s)) {
        return;
    }
    let (Ok(total), Ok(used), Ok(avail)) = (
        parts[1].parse::<u64>(),
        parts[2].parse::<u64>(),
        parts[3].parse::<u64>(),
    ) else {
        return;
    };
    // 0 块的设备（有的内核会给光驱、efivarfs 报 0）没有展示价值
    if total == 0 {
        return;
    }
    let mount = parts[5..].join(" ");
    if raw.disks.iter().any(|d| d.mount == mount) {
        return;
    }
    raw.disks.push(DiskStat {
        fs: parts[0].to_string(),
        mount,
        total: total * 1024,
        used: used * 1024,
        avail: avail * 1024,
    });
}

/// ` 1234 java 12.5 8.3`：进程名可能带空格，夹在 pid 与两个百分比之间。
fn parse_ps(line: &str, raw: &mut Raw) {
    let trimmed = line.trim_start();
    if trimmed.starts_with("PID") || raw.procs.len() >= 5 {
        return;
    }
    let parts: Vec<&str> = trimmed.split_whitespace().collect();
    if parts.len() < 4 {
        return;
    }
    let tail = parts.len();
    let (Ok(pid), Ok(cpu), Ok(mem)) = (
        parts[0].parse::<u32>(),
        parts[tail - 2].parse::<f64>(),
        parts[tail - 1].parse::<f64>(),
    ) else {
        return;
    };
    raw.procs.push(ProcStat {
        pid,
        name: parts[1..tail - 2].join(" "),
        cpu,
        mem,
    });
}

/// 把累计量换算成前端要的占比与速率，同时产出下一次采样用的参照值。
#[allow(clippy::cast_precision_loss)] // 字节数远小于 2^52，转 f64 不会真的丢精度
fn finish(raw: &Raw, prev: Option<&Prev>, now: Instant) -> (SysStats, Prev) {
    let supported = raw.cpu.is_some() && raw.mem_total > 0;

    let cpu_pct = match raw.cpu {
        Some((total, idle)) => match prev {
            // 有上一次样本：用区间差值，反映"此刻"而非常年平均值
            Some(p) if total > p.cpu_total && idle >= p.cpu_idle => {
                let dt = total - p.cpu_total;
                let di = idle - p.cpu_idle;
                pct(dt.saturating_sub(di), dt)
            }
            // 首次采样没有参照，退化成开机以来的平均占用
            _ => pct(total.saturating_sub(idle), total),
        },
        None => 0.0,
    };

    // 各核用同一条规则：有上一轮就做差，没有就报平均值
    let core_pct: Vec<f64> = raw
        .core_cpu
        .iter()
        .enumerate()
        .map(
            |(i, &(total, idle))| match prev.and_then(|p| p.cores.get(i)) {
                Some(&(pt, pi)) if total > pt && idle >= pi => {
                    let dt = total - pt;
                    pct(dt.saturating_sub(idle - pi), dt)
                }
                _ => pct(total.saturating_sub(idle), total),
            },
        )
        .collect();

    let (net_rx, net_tx) = match (prev, prev.and_then(|p| p.at)) {
        (Some(p), Some(at)) if now > at => {
            let secs = now.duration_since(at).as_secs_f64().max(0.2);
            let d_rx = raw.net.0.saturating_sub(p.net_rx) as f64;
            let d_tx = raw.net.1.saturating_sub(p.net_tx) as f64;
            (d_rx / secs, d_tx / secs)
        }
        _ => (0.0, 0.0),
    };

    let mem_used = if raw.mem_avail > 0 {
        raw.mem_total.saturating_sub(raw.mem_avail)
    } else {
        // 3.14 之前没有 MemAvailable，用 free + buffers + cached 近似
        raw.mem_total
            .saturating_sub(raw.mem_free + raw.mem_buffers + raw.mem_cached)
    };

    let stats = SysStats {
        supported,
        reason: if supported {
            String::new()
        } else {
            "该主机不是 Linux 或未挂载 /proc，暂不支持资源监控".to_string()
        },
        uptime_secs: raw.uptime,
        load: raw.load,
        cpu_pct,
        core_pct,
        // `nproc` 拿不到时用解析到的核数兜底，两者都没有按 1 算
        cores: if raw.cores > 0 {
            raw.cores
        } else {
            u32::try_from(raw.core_cpu.len()).unwrap_or(1).max(1)
        },
        mem_total: raw.mem_total,
        mem_used,
        mem_avail: raw.mem_avail,
        mem_cached: raw.mem_buffers + raw.mem_cached,
        swap_total: raw.swap_total,
        swap_used: raw.swap_total.saturating_sub(raw.swap_free),
        disks: raw.disks.clone(),
        net_rx,
        net_tx,
        net_rx_total: raw.net.0,
        net_tx_total: raw.net.1,
        procs: raw.procs.clone(),
    };

    let next = Prev {
        cpu_total: raw.cpu.map_or(0, |c| c.0),
        cpu_idle: raw.cpu.map_or(0, |c| c.1),
        cores: raw.core_cpu.clone(),
        net_rx: raw.net.0,
        net_tx: raw.net.1,
        at: Some(now),
    };

    (stats, next)
}

/// 占比，夹在 0–100 并保留一位小数，避免前端出现 100.00000001%。
#[allow(clippy::cast_precision_loss)] // 同样的理由：时间片计数转 f64 精度足够
fn pct(part: u64, total: u64) -> f64 {
    if total == 0 {
        return 0.0;
    }
    let v = part as f64 / total as f64 * 100.0;
    (v.clamp(0.0, 100.0) * 10.0).round() / 10.0
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "@uptime
12345.67 42000.11
@load
0.15 0.08 0.04 1/234 5678
@stat
cpu  12345 100 4567 890123 1234 0 567 0 0 0
cpu0 6172 50 2283 445061 617 0 283 0 0 0
cpu1 6173 50 2284 445062 617 0 284 0 0 0
@mem
MemTotal:       16384 kB
MemFree:         1024 kB
MemAvailable:    6000 kB
Buffers:          200 kB
Cached:          3000 kB
SwapTotal:       2048 kB
SwapFree:        1024 kB
@cores
8
@net
Inter-|   Receive                                                |  Transmit
 face |bytes    packets errs drop fifo frame compressed multicast|bytes    packets errs drop fifo colls carrier compressed
    lo: 1000 1 0 0 0 0 0 0 1000 1 0 0 0 0 0 0
  eth0: 5000 10 0 0 0 0 0 0 7000 12 0 0 0 0 0 0
@df
Filesystem     1024-blocks     Used Available Capacity Mounted on
/dev/sda1        265600000 199800000  65700000      76% /
tmpfs               16384        0     16384       0% /run
@ps
    PID COMMAND         %CPU %MEM
   1234 java           12.5  8.3
    567 nginx           0.4  0.1
@end
";

    #[test]
    fn parses_each_section() {
        let raw = parse(SAMPLE);
        assert_eq!(raw.uptime, 12_345);
        assert!((raw.load[0] - 0.15).abs() < f64::EPSILON);
        assert_eq!(raw.cores, 8);
        assert_eq!(raw.mem_total, 16_384 * 1024);
        assert_eq!(raw.mem_avail, 6_000 * 1024);
        // 回环被排除，只剩 eth0
        assert_eq!(raw.net, (5_000, 7_000));
        // tmpfs 被过滤，只剩根分区
        assert_eq!(raw.disks.len(), 1);
        assert_eq!(raw.disks[0].mount, "/");
        assert_eq!(raw.disks[0].fs, "/dev/sda1");
        assert_eq!(raw.disks[0].total, 265_600_000 * 1024);
        assert_eq!(raw.disks[0].avail, 65_700_000 * 1024);
        // 汇总行与两个单核行分开存放
        assert_eq!(raw.cpu.map(|c| c.0), Some(908_936));
        assert_eq!(raw.core_cpu.len(), 2);
        // 表头不算进程
        assert_eq!(raw.procs.len(), 2);
        assert_eq!(raw.procs[0].name, "java");
    }

    #[test]
    fn parses_per_core_delta() {
        let raw = parse(SAMPLE);
        let prev = Prev {
            cores: vec![(450_000, 444_000), (450_000, 449_000)],
            ..Prev::default()
        };
        let (stats, next) = finish(&raw, Some(&prev), Instant::now());
        // cpu0：dt=4466、忙 2788 → 62.4%，说明每核各自做差，不是拿总占比平摊
        assert_eq!(stats.core_pct.len(), 2);
        assert!((stats.core_pct[0] - 62.4).abs() < 0.5);
        // cpu1 的 idle 出现回退（不该发生但现实会），退化成开机平均值而不是算出负数
        assert!(stats.core_pct[1] > 0.0);
        // 写回的参照值与本次解析到的核数一致
        assert_eq!(next.cores.len(), 2);
    }

    #[test]
    fn first_sample_uses_boot_average() {
        let raw = parse(SAMPLE);
        let (stats, prev) = finish(&raw, None, Instant::now());
        assert!(stats.supported);
        // total = 908936，idle = 891357，busy ≈ 1.93%
        assert!((stats.cpu_pct - 1.9).abs() < 0.1);
        assert_eq!(stats.mem_used, (16_384 - 6_000) * 1024);
        assert_eq!(stats.mem_cached, 3_200 * 1024);
        assert_eq!(stats.swap_used, 1024 * 1024);
        assert_eq!(prev.cpu_total, 908_936);
        // 首次没有参照，速率只能是 0
        assert!(stats.net_rx.abs() < f64::EPSILON);
        assert_eq!(stats.net_rx_total, 5_000);
    }

    #[test]
    fn second_sample_uses_delta() {
        let raw = parse(SAMPLE);
        let prev = Prev {
            cpu_total: 900_000,
            cpu_idle: 890_000,
            net_rx: 4_000,
            net_tx: 6_000,
            at: Some(
                Instant::now()
                    .checked_sub(std::time::Duration::from_secs(2))
                    .unwrap(),
            ),
            ..Prev::default()
        };
        let (stats, _) = finish(&raw, Some(&prev), Instant::now());
        // 区间内 dt=8936、di=1357，busy ≈ 84.8%
        assert!(stats.cpu_pct > 70.0);
        // 2 秒内收 1000 字节 → 约 500 B/s
        assert!(stats.net_rx > 400.0 && stats.net_rx < 600.0);
    }

    #[test]
    fn non_linux_is_reported_as_unsupported() {
        let raw = parse("@uptime\n1.0 2.0\n@end\n");
        let (stats, _) = finish(&raw, None, Instant::now());
        assert!(!stats.supported);
        assert!(stats.reason.contains("Linux"));
    }
}
