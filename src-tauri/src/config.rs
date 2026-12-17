//! 全局常量：时间、缓冲、路径与协议默认值。
//!
//! 这些数值此前散落在各模块里，改一处要全局搜索；集中后既能一眼看清运行参数，
//! 也便于后续做成可配置项（用户自定义超时、分块大小等）。

use std::time::Duration;

/// 建立 SSH 连接的总超时。握手（TCP + KEX + 认证）超过这个时间即判定失败。
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

/// 交互式认证（OTP / 2FA）等待用户输入的时限。
///
/// 比 `CONNECT_TIMEOUT` 宽得多：翻手机、等短信都要时间；但也不能无限等 ——
/// 用户关掉窗口走开时，连接不能永远挂在认证阶段占着资源。
pub const AUTH_PROMPT_TIMEOUT: Duration = Duration::from_secs(120);

/// 主动保活间隔。挂机时靠 keepalive 维持连接，而不是等服务端空闲超时踢人。
pub const KEEPALIVE_INTERVAL: Duration = Duration::from_secs(30);

/// 连续多少次 keepalive 无回应才判定断线。
pub const KEEPALIVE_MAX_MISSED: usize = 3;

/// SFTP 与本地文件之间单次读写块大小。
pub const TRANSFER_CHUNK: usize = 64 * 1024;

/// 传输进度事件的最小发送间隔，避免每块都触发一次前端重渲染。
pub const TRANSFER_TICK: Duration = Duration::from_millis(120);

/// 每条 SSH 连接同时传输的任务数上限，避免大文件并发把终端与目录浏览挤卡。
pub const TRANSFER_CONCURRENCY: usize = 3;

/// 文本预览单次读取的块大小。前端按块累加，滚到底部再要下一块，
/// 因此再大的日志也能读完，而单次 IPC 不会超过这个量。
pub const PREVIEW_CHUNK_BYTES: usize = 256 * 1024;

/// 判定二进制文件时检查的头部长度（只看首块）。
pub const PREVIEW_SNIFF_BYTES: usize = 8 * 1024;

/// 终端默认列数：前端未传尺寸时的兜底值。
pub const DEFAULT_PTY_COLS: u32 = 120;

/// 终端默认行数：前端未传尺寸时的兜底值。
pub const DEFAULT_PTY_ROWS: u32 = 32;

/// 允许的终端列数范围，超出视为异常输入并夹紧。
pub const PTY_COLS_RANGE: std::ops::RangeInclusive<u32> = 20..=500;

/// 允许的终端行数范围。
pub const PTY_ROWS_RANGE: std::ops::RangeInclusive<u32> = 5..=300;

/// 申请的终端类型。256 色是服务端识别度最好的一种。
pub const TERM_TYPE: &str = "xterm-256color";

/// 终端输出合包上限：攒到这么多字节立刻发，不等计时器。
///
/// 一个 SSH 数据包通常只有几 KB，`cat` 大文件或 `yes` 这类洪峰时读循环
/// 每包都 base64 + 序列化 + 发一次事件，IPC 调用次数会先于带宽成为瓶颈。
pub const PTY_BATCH_BYTES: usize = 32 * 1024;

/// 终端输出合包的最长等待：从这一批第一个字节到达时算起。
///
/// 8ms 小于一帧（120Hz），敲键回显的额外延迟感知不到；比 8ms 更长的等待
/// 在交互输入时就会开始有粘滞感，不建议再调大。
pub const PTY_BATCH_DELAY: Duration = Duration::from_millis(8);

// ---------------------------------------------------------------- 端口转发

/// 端口转发默认绑定地址：只暴露在本机，避免误开成公网代理。
pub const FORWARD_BIND_HOST: &str = "127.0.0.1";

// ---------------------------------------------------------------- 资源监控

/// 单次资源采样的超时。走的是已建立的 SSH 连接，正常在 10–50ms 内返回；
/// 超过这个时间说明链路或远端出了问题，宁可报错也不要让面板一直转圈。
pub const SYSMON_TIMEOUT: Duration = Duration::from_secs(6);

/// 端口扫描的超时。`ss -p` 要遍历 `/proc/*/fd`，机器忙时比采样慢一些。
pub const PORT_SCAN_TIMEOUT: Duration = Duration::from_secs(6);

/// 防火墙探测的超时。`firewall-cmd` 要过 D-Bus、`ufw status` 要读一遍规则，
/// 比端口扫描慢，但再慢就不值得等了，宁可报超时。
pub const FIREWALL_TIMEOUT: Duration = Duration::from_secs(8);

/// 系统识别（读 `/etc/os-release` + `uname -s`）的超时。只跑一次、输出几十字节，
/// 但要在连上后的主流程里同步等结果，所以给得比采样更紧。
pub const OS_PROBE_TIMEOUT: Duration = Duration::from_secs(4);

/// 单次 `exec` 收集输出的上限。采样与端口扫描都只是几十 KB，
/// 设个硬上限是为了防止远端命令写错把内存吃满。
pub const MAX_EXEC_BYTES: usize = 512 * 1024;

// ---------------------------------------------------------------- 本地存储

/// 应用数据目录名（`%APPDATA%\CoreTerm`、`~/.local/share/CoreTerm` 等）。
pub const APP_DIR: &str = "CoreTerm";

/// 应用数据目录本体：Windows 认 `APPDATA`，其余平台退回 `$HOME`。
///
/// 会话文件、`known_hosts`、会话日志都挂在这个目录下，路径只在这里算一次。
pub fn app_dir() -> std::path::PathBuf {
    std::env::var("APPDATA")
        .ok()
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var("HOME").ok().map(std::path::PathBuf::from))
        .unwrap_or_else(|| std::path::PathBuf::from("."))
        .join(APP_DIR)
}

/// 会话配置文件。
pub const SESSIONS_FILE: &str = "sessions.json";

/// 终端会话日志目录（`<app_dir>/logs`）。
pub const LOG_DIR: &str = "logs";

/// 主机密钥指纹文件（OpenSSH `known_hosts` 格式）。
pub const KNOWN_HOSTS_FILE: &str = "known_hosts";

/// 应用生成的 SSH 密钥目录（`<app_dir>/keys`）。
pub const SSH_KEYS_DIR: &str = "keys";

/// 系统凭据库里使用的服务名。
pub const CRED_SERVICE: &str = "CoreTerm";

/// 体检：一条命令采四项，`systemctl --failed` 在服务多的机器上会慢一点
pub const CHECKUP_TIMEOUT: Duration = Duration::from_secs(8);

/// 容器日志：`docker logs --tail` 在日志很多时要读一会儿
pub const DOCKER_LOG_TIMEOUT: Duration = Duration::from_secs(10);

/// 进容器前的 shell 探测：只跑一句 `echo`，超过这个时间就当探不出来
pub const DOCKER_EXEC_TIMEOUT: Duration = Duration::from_secs(6);
