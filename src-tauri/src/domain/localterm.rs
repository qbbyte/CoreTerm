//! 本地终端：直接在本机起一个 shell，不经过 SSH。
//!
//! 复用 SSH 那套 `pty:data` / `pty:exit` 事件与 `Cmd` 指令，前端就不用为本地
//! 会话再写一套终端：标签、分屏、查找、历史、拖路径都照常工作。
//!
//! 为什么一定要 PTY 而不是管道：交互式 shell 要 `isatty`，否则没有提示符、
//! 没有行编辑，`vim` / `top` 直接报错。Windows 走 ConPTY、Unix 走 pty，
//! 两者都由 portable-pty 封装，这里只负责把事件接到现有的前端通道上。

use std::collections::HashMap;
use std::io::{Read, Write};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use portable_pty::{native_pty_system, CommandBuilder, PtySize};
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

use super::sessionlog::{self, SessionLogState};
use super::ssh::Cmd;
use crate::config::{
    DEFAULT_PTY_COLS, DEFAULT_PTY_ROWS, PTY_BATCH_BYTES, PTY_BATCH_DELAY, PTY_COLS_RANGE,
    PTY_ROWS_RANGE, TERM_TYPE,
};
use crate::error::{AppError, AppResult};
use crate::events::{EventSink, PtyExit};

/// 可选的本机 shell。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShellOption {
    /// 存进会话的标识：`pwsh` / `powershell` / `cmd` / `wsl:Ubuntu` / `/bin/zsh`
    pub id: String,
    /// 列表里显示的名字
    pub label: String,
    /// 是不是 WSL：前端据此提示「走的是 Linux 环境，路径要写字面量」
    pub wsl: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalOpts {
    /// 空串 = 用平台默认 shell
    #[serde(default)]
    pub shell: String,
    #[serde(default = "default_cols")]
    pub cols: u32,
    #[serde(default = "default_rows")]
    pub rows: u32,
    /// 要记会话日志时传文件名主干（会话名 + 时间戳）；不传就不记
    #[serde(default)]
    pub log_name: Option<String>,
}

fn default_cols() -> u32 {
    DEFAULT_PTY_COLS
}

fn default_rows() -> u32 {
    DEFAULT_PTY_ROWS
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenResult {
    pub session_id: String,
    /// 实际启动的 shell 名，作为终端标题上的 banner
    pub shell: String,
    /// 实际开始记录的日志文件；没开记录时为 `None`
    pub log_path: Option<String>,
}

/// 本地终端表：key 与 SSH 会话 id 一样，只是没有连接句柄。
///
/// `Arc` 是为了能让后台任务在 shell 自己退出时把条目摘掉 —— 命令层只拿得到
/// `State<'_, LocalState>` 的借用，活不到 `'static` 的任务里。
#[derive(Clone, Debug, Default)]
pub struct LocalState {
    sessions: Arc<Mutex<HashMap<String, mpsc::Sender<Cmd>>>>,
}

impl LocalState {
    fn register(&self, id: String, tx: mpsc::Sender<Cmd>) {
        if let Ok(mut map) = self.sessions.lock() {
            map.insert(id, tx);
        }
    }

    fn sender(&self, id: &str) -> Option<mpsc::Sender<Cmd>> {
        self.sessions.lock().ok()?.get(id).cloned()
    }

    fn drop_session(&self, id: &str) {
        if let Ok(mut map) = self.sessions.lock() {
            map.remove(id);
        }
    }
}

/// 写入键盘输入。
pub(crate) async fn write_input(state: &LocalState, id: &str, data: &str) -> AppResult<()> {
    let tx = state
        .sender(id)
        .ok_or_else(|| AppError::not_connected("本地终端不存在或已退出"))?;
    tx.send(Cmd::Data(data.as_bytes().to_vec()))
        .await
        .map_err(|_| AppError::not_connected("本地终端已退出"))
}

/// 窗口尺寸变化。
pub(crate) async fn resize(state: &LocalState, id: &str, cols: u32, rows: u32) -> AppResult<()> {
    let tx = state
        .sender(id)
        .ok_or_else(|| AppError::not_connected("本地终端不存在或已退出"))?;
    tx.send(Cmd::Resize(cols, rows))
        .await
        .map_err(|_| AppError::not_connected("本地终端已退出"))
}

/// 关掉本地 shell：先摘表，再发 Close，读端会在进程退出后补一个 `pty:exit`。
pub(crate) async fn close(state: &LocalState, id: &str) -> AppResult<()> {
    let tx = state
        .sender(id)
        .ok_or_else(|| AppError::not_connected("本地终端不存在或已退出"))?;
    state.drop_session(id);
    let _ = tx.send(Cmd::Close).await;
    Ok(())
}

/// 起一个本地 shell，返回会话 id。
///
/// 同步函数：pty 的创建与 spawn 本身就是瞬时的，读写各自丢进 blocking 线程，
/// 这里没有任何 `.await`，标成 async 只会多一层包装。
pub(crate) fn open(
    sink: Arc<dyn EventSink>,
    logs: &SessionLogState,
    state: &LocalState,
    opts: LocalOpts,
) -> AppResult<OpenResult> {
    let (program, args, label) = resolve(&opts.shell)?;
    let cols = opts
        .cols
        .clamp(*PTY_COLS_RANGE.start(), *PTY_COLS_RANGE.end());
    let rows = opts
        .rows
        .clamp(*PTY_ROWS_RANGE.start(), *PTY_ROWS_RANGE.end());

    let pair = native_pty_system()
        .openpty(PtySize {
            rows: u16::try_from(rows).unwrap_or(32),
            cols: u16::try_from(cols).unwrap_or(120),
            pixel_width: 0,
            pixel_height: 0,
        })
        .map_err(|e| AppError::other(format!("创建本机终端失败：{e}")))?;

    let mut cmd = CommandBuilder::new(&program);
    for a in &args {
        cmd.arg(a);
    }
    // 不设 TERM 的话，很多 shell 会退回无色草稿模式，方向键也未必可用
    cmd.env("TERM", TERM_TYPE);

    let mut child = pair
        .slave
        .spawn_command(cmd)
        .map_err(|e| AppError::other(format!("启动 {program} 失败：{e}")))?;
    // slave 必须马上丢掉：留着它，读端永远等不到 EOF，shell 退出后标签不会变灰
    drop(pair.slave);

    let master = pair.master;
    let reader = master
        .try_clone_reader()
        .map_err(|e| AppError::other(format!("读取本机终端失败：{e}")))?;
    let mut writer = master
        .take_writer()
        .map_err(|e| AppError::other(format!("写入本机终端失败：{e}")))?;

    let id = uuid::Uuid::new_v4().to_string();
    let (tx, mut rx) = mpsc::channel::<Cmd>(64);
    state.register(id.clone(), tx.clone());

    // 日志在读循环之前开好：shell 第一次画提示符的数据包就是最早的输出，
    // 晚一步开文件就漏了开头。开不出来只影响记录，不影响本地终端本身。
    let log_path = opts
        .log_name
        .as_deref()
        .and_then(|name| sessionlog::start(logs, &id, name).ok());

    // 读循环：阻塞读放在独立线程里，不占 async 执行器。
    //
    // 用 `std::thread::spawn` 而不是 `tokio::task::spawn_blocking`：`open` 由同步的
    // Tauri 命令直接调用，跑在 WebView 的 IPC 回调（主线程）上，那里没有 Tokio
    // runtime，`spawn_blocking` 会立刻 panic（且 panic 穿过 COM 回调会直接 abort）。
    spawn_output_pump(reader, sink, id.clone(), state.clone(), tx);

    // 写循环：键盘输入、尺寸变化、关闭都从这条通道来
    let _write_thread = std::thread::spawn(move || {
        while let Some(cmd) = rx.blocking_recv() {
            match cmd {
                Cmd::Data(bytes) => {
                    if writer.write_all(&bytes).is_err() {
                        break;
                    }
                    let _ = writer.flush();
                }
                Cmd::Resize(c, r) => {
                    let _ = master.resize(PtySize {
                        rows: u16::try_from(r).unwrap_or(32),
                        cols: u16::try_from(c).unwrap_or(120),
                        pixel_width: 0,
                        pixel_height: 0,
                    });
                }
                Cmd::Close => break,
            }
        }
        // 关窗口或 shell 已退出：杀掉进程再回收，避免留下僵尸 shell
        let _ = child.kill();
        let _ = child.wait();
    });

    Ok(OpenResult {
        session_id: id,
        shell: label,
        log_path,
    })
}

/// 输出泵：读线程只管阻塞读 pty 并把块丢进标准库通道；合包线程按与 SSH
/// 读循环同一套策略攒批 —— 满 `PTY_BATCH_BYTES` 立刻发，否则最多等
/// `PTY_BATCH_DELAY` —— 再经 `EventSink::pty_data` 送出。
///
/// 读端断开 = shell 自己退出或 pty 被关：先把最后一批数据送完，再摘表、
/// 发 `pty_exit`（标签随之变灰），并叫醒写循环。线程句柄不 join，
/// 随 pty 关闭自然退出，应用退出时随进程回收。
fn spawn_output_pump(
    mut reader: Box<dyn Read + Send>,
    sink: Arc<dyn EventSink>,
    id: String,
    state: LocalState,
    tx: mpsc::Sender<Cmd>,
) {
    let (batch_tx, batch_rx) = std::sync::mpsc::channel::<Vec<u8>>();
    let _read_thread = std::thread::spawn(move || {
        let mut buf = [0u8; 8192];
        loop {
            match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if batch_tx.send(buf[..n].to_vec()).is_err() {
                        break;
                    }
                }
            }
        }
        // 丢掉发送端即关闭管道：合包线程会把剩余数据送完，再发 pty:exit
    });

    let _flush_thread = std::thread::spawn(move || {
        let mut pending: Vec<u8> = Vec::with_capacity(PTY_BATCH_BYTES);
        let mut closed = false;
        // 先阻塞等第一批：没输出时不空转，也不启动计时器
        while !closed {
            let Ok(first) = batch_rx.recv() else {
                break;
            };
            pending.extend_from_slice(&first);
            let deadline = Instant::now() + PTY_BATCH_DELAY;
            while pending.len() < PTY_BATCH_BYTES {
                let Some(left) = deadline.checked_duration_since(Instant::now()) else {
                    break;
                };
                match batch_rx.recv_timeout(left) {
                    Ok(chunk) => pending.extend_from_slice(&chunk),
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => break,
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                        closed = true;
                        break;
                    }
                }
            }
            sink.pty_data(&id, &pending);
            pending.clear();
        }
        // 数据已全部送出，摘表并通知前端，标签随之变灰
        state.drop_session(&id);
        sink.pty_exit(PtyExit { id: id.clone() });
        // 顺带叫醒写循环，别让阻塞线程一直挂着
        let _ = tx.blocking_send(Cmd::Close);
    });
}

/// 会话里存的值 → 要启动的程序与参数。
fn resolve(shell: &str) -> AppResult<(String, Vec<String>, String)> {
    let id = shell.trim();
    if id.is_empty() || id == "auto" {
        return Ok(default_shell());
    }
    if let Some(distro) = id.strip_prefix("wsl:") {
        let name = distro.trim();
        let mut args = Vec::new();
        if !name.is_empty() {
            args.push("-d".to_string());
            args.push(name.to_string());
        }
        let label = if name.is_empty() {
            "WSL（默认发行版）".to_string()
        } else {
            format!("WSL · {name}")
        };
        return Ok(("wsl.exe".to_string(), args, label));
    }
    match id {
        "wsl" => Ok(("wsl.exe".to_string(), Vec::new(), "WSL".to_string())),
        "pwsh" => Ok((
            "pwsh".to_string(),
            vec!["-NoLogo".to_string()],
            "PowerShell 7".to_string(),
        )),
        "powershell" => Ok((
            "powershell.exe".to_string(),
            vec!["-NoLogo".to_string()],
            "Windows PowerShell".to_string(),
        )),
        "cmd" => Ok((
            "cmd.exe".to_string(),
            // 中文 Windows 的 cmd 默认按 OEM 代码页（936）输出，前端按 UTF-8 解码会乱码；
            // 先切到 65001，`ipconfig`、`dir` 之类的中文才正常
            vec!["/k".to_string(), "chcp 65001>nul".to_string()],
            "命令提示符".to_string(),
        )),
        // 绝对路径（Unix 的 $SHELL）：当登录 shell 起，读到用户的完整环境
        path if path.starts_with('/') => {
            let name = path.rsplit('/').next().unwrap_or(path).to_string();
            Ok((path.to_string(), vec!["-l".to_string()], name))
        }
        other => Err(AppError::other(format!("不认识的本地 shell：{other}"))),
    }
}

/// 平台默认 shell：Windows 优先 PowerShell 7，Unix 用 `$SHELL`。
fn default_shell() -> (String, Vec<String>, String) {
    #[cfg(windows)]
    {
        if in_path("pwsh.exe") {
            return resolve("pwsh").unwrap_or_else(|_| fallback_hint());
        }
        if in_path("powershell.exe") {
            return resolve("powershell").unwrap_or_else(|_| fallback_hint());
        }
        resolve("cmd").unwrap_or_else(|_| fallback_hint())
    }
    #[cfg(not(windows))]
    {
        let sh = std::env::var("SHELL").unwrap_or_default();
        if sh.starts_with('/') {
            return resolve(&sh).unwrap_or_else(|_| fallback_hint());
        }
        resolve("/bin/sh").unwrap_or_else(|_| fallback_hint())
    }
}

/// 兜底：连 `sh` 都起不来时给一个能看懂的错，而不是 panic。
fn fallback_hint() -> (String, Vec<String>, String) {
    ("sh".to_string(), Vec::new(), "sh".to_string())
}

/// 探测本机可用的 shell，给「本地终端」弹窗列表用。
pub(crate) fn probe() -> Vec<ShellOption> {
    let mut out: Vec<ShellOption> = Vec::new();

    #[cfg(windows)]
    {
        for (id, label) in [
            ("pwsh", "PowerShell 7"),
            ("powershell", "Windows PowerShell"),
            ("cmd", "命令提示符"),
        ] {
            // cmd 在每台 Windows 上都有，不去 PATH 里碰运气
            if id == "cmd" || in_path(&format!("{id}.exe")) {
                out.push(ShellOption {
                    id: id.to_string(),
                    label: label.to_string(),
                    wsl: false,
                });
            }
        }
        // WSL 发行版：没有装 WSL 时 `wsl -l -q` 直接失败，这里静默跳过
        for distro in wsl_distros() {
            out.push(ShellOption {
                id: format!("wsl:{distro}"),
                label: format!("WSL · {distro}"),
                wsl: true,
            });
        }
    }

    #[cfg(not(windows))]
    {
        let mut seen: Vec<String> = Vec::new();
        let mut push = |path: &str| {
            if !path.is_empty() && !seen.iter().any(|p| p == path) {
                seen.push(path.to_string());
                let name = path.rsplit('/').next().unwrap_or(path).to_string();
                out.push(ShellOption {
                    id: path.to_string(),
                    label: name,
                    wsl: false,
                });
            }
        };
        if let Ok(sh) = std::env::var("SHELL") {
            push(&sh);
        }
        for p in ["/bin/bash", "/bin/zsh", "/usr/bin/fish", "/bin/sh"] {
            if std::path::Path::new(p).is_file() {
                push(p);
            }
        }
    }

    out
}

/// 在 `PATH` 里找可执行文件：只做文件名存在性判断，够用于「装没装」。
#[cfg(windows)]
fn in_path(name: &str) -> bool {
    let Ok(path) = std::env::var("PATH") else {
        return false;
    };
    std::env::split_paths(&path).any(|dir| dir.join(name).is_file())
}

/// 列出 WSL 发行版。
///
/// `wsl.exe -l -q` 的输出是 **UTF-16LE**（不是控制台代码页），直接按 UTF-8 读会
/// 得到一串带 `\0` 的乱码，所以这里手动解码后再按行切。
#[cfg(windows)]
fn wsl_distros() -> Vec<String> {
    let Ok(out) = std::process::Command::new("wsl.exe")
        .args(["-l", "-q"])
        .output()
    else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    let raw = &out.stdout;
    // 去掉 BOM
    let body = if raw.starts_with(&[0xFF, 0xFE]) {
        &raw[2..]
    } else {
        raw
    };
    let units: Vec<u16> = body
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    String::from_utf16_lossy(&units)
        .lines()
        .map(|l| l.trim().trim_matches('\u{0}').trim().to_string())
        .filter(|l| !l.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use super::{close, open, resolve, LocalOpts, LocalState, SessionLogState};
    use crate::events::{
        AuthPrompt, EventSink, LogData, LogExit, Notice, PtyExit, TransferProgress,
    };

    /// 只关心"能不能起来"，不校验输出内容：不同 shell 的提示符千差万别
    struct NullSink;

    impl EventSink for NullSink {
        fn pty_data(&self, _id: &str, _bytes: &[u8]) {}
        fn pty_exit(&self, _payload: PtyExit) {}
        fn transfer(&self, _payload: TransferProgress) {}
        fn log_data(&self, _payload: LogData) {}
        fn log_exit(&self, _payload: LogExit) {}
        fn auth_prompt(&self, _payload: AuthPrompt) {}
        fn notice(&self, _payload: Notice) {}
    }

    #[test]
    fn wsl_id_maps_to_distro_args() {
        let (program, args, label) = resolve("wsl:Ubuntu").expect("WSL 映射");
        assert_eq!(program, "wsl.exe");
        assert_eq!(args, vec!["-d".to_string(), "Ubuntu".to_string()]);
        assert_eq!(label, "WSL · Ubuntu");
    }

    #[test]
    fn unix_shell_path_runs_as_login_shell() {
        let (program, args, label) = resolve("/bin/zsh").expect("绝对路径映射");
        assert_eq!(program, "/bin/zsh");
        assert_eq!(args, vec!["-l".to_string()]);
        assert_eq!(label, "zsh");
    }

    #[test]
    fn unknown_shell_is_rejected() {
        // 只认白名单与绝对路径：拼错的标识要报错，而不是当成命令名去起进程
        assert!(resolve("bash").is_err());
    }

    /// 真起一个 shell 再关掉：pty 申请、进程启动、关闭清理这条链路都走到。
    /// 不等待提示符，避免不同平台上"输出时机"造成的抖动。
    #[tokio::test(flavor = "multi_thread")]
    async fn opens_and_closes_a_local_shell() {
        let state = LocalState::default();
        let logs = SessionLogState::default();
        let sink: Arc<dyn EventSink> = Arc::new(NullSink);
        let res = open(
            sink,
            &logs,
            &state,
            LocalOpts {
                shell: String::new(),
                cols: 80,
                rows: 24,
                log_name: None,
            },
        )
        .expect("本机 shell 应该能起来");
        assert!(!res.session_id.is_empty());
        // 给读线程一点时间把 pty 打开，再关，避免刚建好就被拆掉
        tokio::time::sleep(Duration::from_millis(200)).await;
        close(&state, &res.session_id).await.expect("关掉本地终端");
        // 关闭后会话表里不该留下条目
        assert!(close(&state, &res.session_id).await.is_err());
    }
}
