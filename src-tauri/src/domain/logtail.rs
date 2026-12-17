//! 服务器日志实时跟读：借会话已有的连接开一条 `exec` 通道跑 `tail -F` 或
//! `journalctl -f`，把远端每推来的一块文本通过 `EventSink` 发到前端。
//!
//! 为什么不复用终端通道：终端里 `tail -f` 的输出会和用户自己的命令混在一屏，
//! 也没法在面板里过滤、暂停、清空。这里单开一条通道，跟读和敲命令互不干扰。
//!
//! 为什么不复用 `exec_collect`：它是一次性收集到 EOF 的，日志永远没有 EOF。

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use russh::{client, ChannelMsg};
use tokio::sync::RwLock;
use tokio::task::JoinHandle;

use crate::error::AppResult;
use crate::events::{EventSink, LogData, LogExit};

use super::ssh::{ClientHandler, SshState};

/// 会话句柄：`Arc<RwLock<_>>` 让跟读任务和转发、采样共享同一条连接。
type SessHandle = Arc<RwLock<client::Handle<ClientHandler>>>;

/// 跟读方式：普通日志文件、systemd 的 journal，还是某个容器的日志。
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TailMode {
    File,
    Journal,
    Container,
}

/// 每个会话同时只有一条跟读任务：换文件时先停旧的，避免两条 `tail` 抢着推。
#[derive(Default)]
pub struct LogTailState {
    tasks: Mutex<HashMap<String, JoinHandle<()>>>,
}

impl LogTailState {
    /// 停掉某个会话上的跟读（没有就什么也不做）。
    pub fn stop(&self, id: &str) {
        let task = self.tasks.lock().ok().and_then(|mut m| m.remove(id));
        if let Some(task) = task {
            task.abort();
        }
    }

    fn put(&self, id: &str, task: JoinHandle<()>) {
        if let Ok(mut m) = self.tasks.lock() {
            m.insert(id.to_string(), task);
        }
    }
}

/// 把用户给的路径安全地拼进远端命令。
///
/// 只做两件事：拒绝控制字符（防止拼出多行命令），再把单引号转义。
/// 不做「只允许 /var/log」这类白名单 —— 应用日志、nginx 日志、容器日志
/// 到处都有，限制死反而没法用。
fn quote_arg(raw: &str) -> AppResult<String> {
    let text = raw.trim();
    if text.is_empty() {
        return Err("要填日志文件路径或 systemd 单元名".into());
    }
    if text.len() > 512 {
        return Err("路径太长了".into());
    }
    if text.chars().any(char::is_control) {
        return Err("路径里有不可见字符".into());
    }
    if text.starts_with('-') {
        return Err("路径不能以 - 开头".into());
    }
    Ok(format!("'{}'", text.replace('\'', r"'\''")))
}

/// 拼远端命令。
fn build_command(mode: TailMode, arg: &str, lines: u32) -> AppResult<String> {
    let quoted = quote_arg(arg)?;
    let n = lines.clamp(10, 5000);
    Ok(match mode {
        TailMode::File => {
            if !arg.trim().starts_with('/') {
                return Err("日志文件要写绝对路径，比如 /var/log/messages".into());
            }
            // -F：文件被 logrotate 换掉后还能接着读（-f 会停在旧 inode 上）
            format!("tail -F -n {n} -- {quoted} 2>&1")
        }
        TailMode::Journal => {
            format!("journalctl -f -n {n} -o short-iso --no-pager -u {quoted} 2>&1")
        }
        // `docker logs -f` 不像 `tail -F`：容器重启后它会自己结束（日志流断了），
        // 所以只在跑着的容器上开；它也没有「行」的概念之外的东西，`--tail` 就是行数上限。
        // 容器名照旧走 quote_arg：单引号被转义，拼不出第二条命令。
        TailMode::Container => format!("docker logs --follow --tail {n} {quoted} 2>&1"),
    })
}

/// 开始跟读。已有任务会先被停掉。
pub fn start(
    state: &SshState,
    tails: &LogTailState,
    sink: Arc<dyn EventSink>,
    id: &str,
    target: &str,
    mode: TailMode,
    lines: u32,
) -> AppResult<()> {
    let handle = state.handle(id)?;
    let cmd = build_command(mode, target, lines)?;
    let shown = target.trim().to_string();
    let session = id.to_string();

    tails.stop(id);
    let task = tokio::spawn(async move {
        let reason = run(handle, &cmd, &sink, &session, &shown).await;
        sink.log_exit(LogExit {
            id: session.clone(),
            target: shown,
            reason,
        });
    });
    tails.put(id, task);
    Ok(())
}

/// 打通通道并一直读到远端结束，返回结束原因（给用户看的一句话）。
async fn run(
    handle: SessHandle,
    cmd: &str,
    sink: &Arc<dyn EventSink>,
    id: &str,
    target: &str,
) -> String {
    let mut channel = {
        let h = handle.read().await;
        match h.channel_open_session().await {
            Ok(ch) => ch,
            Err(e) => return format!("打不开日志通道：{e}"),
        }
    };
    if let Err(e) = channel.exec(true, cmd).await {
        return format!("远端拒绝执行：{e}");
    }

    let mut buf: Vec<u8> = Vec::with_capacity(8 * 1024);
    loop {
        let Some(msg) = channel.wait().await else {
            break;
        };
        match msg {
            ChannelMsg::Data { data } | ChannelMsg::ExtendedData { data, .. } => {
                buf.extend_from_slice(&data);
                // 按 UTF-8 边界切，避免把一个多字节字符劈成两半
                let cut = match std::str::from_utf8(&buf) {
                    Ok(_) => buf.len(),
                    Err(e) => e.valid_up_to(),
                };
                if cut > 0 {
                    let text = String::from_utf8_lossy(&buf[..cut]).to_string();
                    buf.drain(..cut);
                    sink.log_data(LogData {
                        id: id.to_string(),
                        target: target.to_string(),
                        text,
                    });
                }
                // 极小概率一直凑不出一个完整字符，别让缓冲无限涨
                if buf.len() > 64 * 1024 {
                    buf.clear();
                }
            }
            ChannelMsg::Eof | ChannelMsg::Close => break,
            _ => {}
        }
    }
    "已停止跟着看了".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 单引号被转义而不是把命令拼断() {
        assert_eq!(quote_arg("/tmp/a'b.log").unwrap(), r"'/tmp/a'\''b.log'");
    }

    #[test]
    fn 控制字符与短横线开头的参数被拒() {
        assert!(quote_arg("/var/log/a\nb.log").is_err());
        assert!(quote_arg("--exec=rm -rf /").is_err());
        assert!(quote_arg("   ").is_err());
    }

    #[test]
    fn 文件模式必须绝对路径并带_f() {
        let cmd = build_command(TailMode::File, "/var/log/messages", 200).unwrap();
        assert_eq!(cmd, "tail -F -n 200 -- '/var/log/messages' 2>&1");
        assert!(build_command(TailMode::File, "messages", 200).is_err());
    }

    #[test]
    fn journal_模式拼出_unit_参数() {
        let cmd = build_command(TailMode::Journal, "nginx", 50).unwrap();
        assert_eq!(
            cmd,
            "journalctl -f -n 50 -o short-iso --no-pager -u 'nginx' 2>&1"
        );
    }

    #[test]
    fn container_模式拼出_docker_logs_follow() {
        let cmd = build_command(TailMode::Container, "web-1", 200).unwrap();
        assert_eq!(cmd, "docker logs --follow --tail 200 'web-1' 2>&1");
        // 名字里的引号被转义，注入不进第二条命令
        let cmd = build_command(TailMode::Container, "a'; rm -rf / #", 10).unwrap();
        assert_eq!(
            cmd,
            r"docker logs --follow --tail 10 'a'\''; rm -rf / #' 2>&1"
        );
    }

    #[test]
    fn 行数被钳在十到五千之间() {
        assert!(build_command(TailMode::File, "/var/log/a", 1)
            .unwrap()
            .contains("-n 10"));
        assert!(build_command(TailMode::File, "/var/log/a", 99999)
            .unwrap()
            .contains("-n 5000"));
    }
}
