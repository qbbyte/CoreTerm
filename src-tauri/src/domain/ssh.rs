pub(crate) mod forward;
mod known_hosts;
mod proxy;
pub mod sftp;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use russh::client;
use russh::client::Msg;
use russh::keys::agent::client::{AgentClient, AgentStream};
use russh::keys::{load_secret_key, HashAlg, PrivateKeyWithHashAlg, PublicKey};
use russh::ChannelMsg;
use russh::MethodKind;
use russh::Signer;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, oneshot, RwLock};
use tokio::time::{sleep_until, timeout, Instant};

use crate::config::{
    AUTH_PROMPT_TIMEOUT, CONNECT_TIMEOUT, DEFAULT_PTY_COLS, DEFAULT_PTY_ROWS, KEEPALIVE_INTERVAL,
    KEEPALIVE_MAX_MISSED, MAX_EXEC_BYTES, PTY_BATCH_BYTES, PTY_BATCH_DELAY, PTY_COLS_RANGE,
    PTY_ROWS_RANGE, TERM_TYPE,
};
use crate::error::{AppError, AppResult};
use crate::events::{AuthPrompt, AuthPromptItem, EventSink, Notice, PtyExit};

use super::sessionlog::{self, SessionLogState};
use super::sysmon::Prev;

// ---------------------------------------------------------------- 主机密钥校验

#[derive(Clone, Copy, PartialEq, Eq)]
enum KeyState {
    Trusted,
    TrustedNew,
    Unknown,
    Mismatch,
}

#[derive(Clone)]
struct KeyOutcome {
    state: KeyState,
    fingerprint: String,
    openssh: String,
    stored_fingerprint: String,
}

/// 远端转发表：服务端替我们监听的端口 → 本机目标地址。
///
/// 通道是在 `Handler` 回调里被服务端推过来的，那里拿不到 `SshState`，
/// 所以这张表用 `Arc` 同时交给 `ClientHandler` 和 `SshState` 持有。
pub(crate) type RemoteTargets = Arc<Mutex<HashMap<u32, (String, u16)>>>;

/// TOFU 校验器：已知且一致 → 放行；已知但不一致 → 阻断；未知 → 阻断并回传指纹，等用户确认。
pub struct ClientHandler {
    hostkey: String,
    known_path: PathBuf,
    /// 系统 OpenSSH 的 `known_hosts`：只读复用，不往里写
    system_path: Option<PathBuf>,
    accept_fingerprint: Option<String>,
    /// 本次连接是否接受服务端开 agent 转发通道（`ForwardAgent`）
    forward_agent: bool,
    /// 只有最终目标那条握手带 sink：转发失败要能写进事件日志
    sink: Option<Arc<dyn EventSink>>,
    outcome: Arc<Mutex<Option<KeyOutcome>>>,
    remote: RemoteTargets,
}

impl client::Handler for ClientHandler {
    type Error = russh::Error;

    async fn check_server_key(&mut self, key: &PublicKey) -> Result<bool, Self::Error> {
        let fingerprint = key.fingerprint(HashAlg::Sha256).to_string();
        let Ok(openssh) = key.to_openssh() else {
            return Ok(false);
        };

        // 应用自己的记录优先，其次是系统 OpenSSH 的：用户在终端里 ssh 过的机器
        // 不必在应用里再确认一遍
        let stored = known_hosts::lookup(&self.known_path, &self.hostkey).or_else(|| {
            self.system_path
                .as_deref()
                .and_then(|p| known_hosts::lookup(p, &self.hostkey))
        });
        let accepted = self
            .accept_fingerprint
            .as_deref()
            .is_some_and(|fp| fp == fingerprint);

        let (allowed, state, stored_fp) = match stored {
            Some(old) if old.trim() == openssh.trim() => (true, KeyState::Trusted, String::new()),
            // 用户看过新旧指纹后明确确认：把新指纹写进应用自己的 known_hosts。
            // 旧记录若来自系统文件，应用不去改它，而是靠"自己的优先"盖过它。
            _ if accepted => {
                let _ = known_hosts::append(&self.known_path, &self.hostkey, &openssh);
                (true, KeyState::TrustedNew, String::new())
            }
            Some(old) => {
                let fp = PublicKey::from_openssh(old.trim()).map_or_else(
                    |_| "无法解析".to_string(),
                    |k| k.fingerprint(HashAlg::Sha256).to_string(),
                );
                (false, KeyState::Mismatch, fp)
            }
            None => (false, KeyState::Unknown, String::new()),
        };

        if let Ok(mut guard) = self.outcome.lock() {
            *guard = Some(KeyOutcome {
                state,
                fingerprint,
                openssh,
                stored_fingerprint: stored_fp,
            });
        }

        Ok(allowed)
    }

    /// 服务端把 agent 转发的通道推过来：桥接到本机 ssh-agent 的 socket / 命名管道。
    async fn server_channel_open_agent_forward(
        &mut self,
        channel: russh::Channel<Msg>,
        _session: &mut client::Session,
    ) -> Result<(), Self::Error> {
        // 没要求转发的会话直接丢通道，别把本机 agent 暴露出去
        if !self.forward_agent {
            return Ok(());
        }
        let sink = self.sink.clone();
        tokio::spawn(async move {
            let mut agent = match agent_stream().await {
                Ok(a) => a,
                Err(e) => {
                    // 连接本身已经成功，这里只是转发没生效：记一条警告，
                    // 用户在远端用 agent 认证失败时至少能查到原因。
                    if let Some(s) = sink {
                        s.notice(Notice {
                            level: "warn".to_string(),
                            scope: "ForwardAgent".to_string(),
                            text: format!("agent 转发未生效：{e}"),
                        });
                    }
                    return;
                }
            };
            let mut stream = channel.into_stream();
            let _ = tokio::io::copy_bidirectional(&mut stream, &mut agent).await;
        });
        Ok(())
    }

    /// 服务端在 `-R` 监听的端口上收到连接，把通道推过来：按端口查本机目标并接管。
    async fn server_channel_open_forwarded_tcpip(
        &mut self,
        channel: russh::Channel<Msg>,
        _connected_address: &str,
        connected_port: u32,
        _originator_address: &str,
        _originator_port: u32,
        _session: &mut client::Session,
    ) -> Result<(), Self::Error> {
        let target = self
            .remote
            .lock()
            .ok()
            .and_then(|m| m.get(&connected_port).cloned());
        // 表里没有说明规则刚被停掉，直接丢掉这条通道即可
        let Some((host, port)) = target else {
            return Ok(());
        };
        tokio::spawn(async move {
            let Ok(mut sock) = TcpStream::connect((host.as_str(), port)).await else {
                return;
            };
            let mut stream = channel.into_stream();
            let _ = tokio::io::copy_bidirectional(&mut stream, &mut sock).await;
        });
        Ok(())
    }
}

// ---------------------------------------------------------------- 数据模型

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectOpts {
    pub host: String,
    pub port: u16,
    pub user: String,
    /// 密码认证时是登录密码；私钥认证时忽略
    #[serde(default)]
    pub password: String,
    /// 私钥认证：私钥文件绝对路径（为空则走密码认证）
    #[serde(default)]
    pub key_path: Option<String>,
    /// 私钥口令（加密私钥才需要）
    #[serde(default)]
    pub key_passphrase: Option<String>,
    /// 用系统 ssh-agent 认证；打开后忽略密码与私钥路径
    #[serde(default)]
    pub use_agent: bool,
    /// 连上后把本机 ssh-agent 转发给远端（等价于 `ssh -A`），
    /// 远端再跳机器时可以直接用本机的密钥
    #[serde(default)]
    pub forward_agent: bool,
    /// 用户已确认过的主机指纹；第二次连接时回传，用于把公钥写入 `known_hosts`。
    #[serde(default)]
    pub accept_fingerprint: Option<String>,
    /// 首次申请 PTY 时的终端列数；由前端按容器实际尺寸算出，缺省回退 120
    #[serde(default = "default_cols")]
    pub cols: u32,
    /// 首次申请 PTY 时的终端行数；缺省回退 32
    #[serde(default = "default_rows")]
    pub rows: u32,
    /// 连接途径：不填等于直连
    #[serde(default)]
    pub proxy: Option<ProxySpec>,
    /// 发起连接的标签 id。只用来把认证提问路由回正确的弹窗，不参与连接本身。
    #[serde(default)]
    pub client_id: String,
    /// 要记会话日志时传文件名主干（会话名 + 时间戳）；不传就不记。
    ///
    /// 由连接这一侧开文件而不是前端连上后再发命令：提示符与登录 banner 往往就是
    /// 最早的几个数据包，晚一步就漏了开头。
    #[serde(default)]
    pub log_name: Option<String>,
}

/// 连接途径。三种形态共用一套握手与认证，只是底层字节流的来源不同。
///
/// `rename_all_fields` 不能省：enum 上的 `rename_all` 只改变体名，
/// 字段仍按 Rust 命名输出，前端发的 `keyPath` 会被静默忽略。
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "kind"
)]
pub enum ProxySpec {
    /// 直连（显式写出来的默认值）
    Direct,
    /// 先连 SOCKS5 代理，再从代理里连目标；只支持无认证代理
    Socks5 { host: String, port: u16 },
    /// 跳板机：先登一台机器，再从它 `direct-tcpip` 到目标
    Jump {
        host: String,
        port: u16,
        #[serde(default = "default_user")]
        user: String,
        #[serde(default)]
        password: String,
        #[serde(default)]
        key_path: Option<String>,
        #[serde(default)]
        key_passphrase: Option<String>,
        /// 是否把跳板机密码存入系统凭据库（密码本身不落 sessions.json）
        #[serde(default)]
        save_password: bool,
        /// 这一跳的认证方式：inherit / password / key / agent；缺省沿用旧行为
        #[serde(default)]
        auth_type: Option<String>,
    },
    /// 跳板链：`hops[0]` 是最外一层，依次往里穿，最后到目标。
    /// 单跳也走这里；`Jump` 只为读老 `sessions.json` 保留。
    Chain { hops: Vec<HopSpec> },
}

/// 链上的一跳，字段与单跳板机同构。
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HopSpec {
    pub host: String,
    #[serde(default = "default_port")]
    pub port: u16,
    #[serde(default = "default_user")]
    pub user: String,
    #[serde(default)]
    pub password: String,
    #[serde(default)]
    pub key_path: Option<String>,
    #[serde(default)]
    pub key_passphrase: Option<String>,
    #[serde(default)]
    pub save_password: bool,
    /// 这一跳的认证方式：inherit / password / key / agent；None 等价 inherit
    #[serde(default)]
    pub auth_type: Option<String>,
}

fn default_port() -> u16 {
    22
}

fn default_user() -> String {
    "root".to_string()
}

fn default_cols() -> u32 {
    DEFAULT_PTY_COLS
}

fn default_rows() -> u32 {
    DEFAULT_PTY_ROWS
}

#[derive(Serialize)]
pub struct ConnectResult {
    pub session_id: String,
    pub banner: String,
    pub fingerprint: String,
    /// 实际开始记录的日志文件；没开记录或开文件失败时为 `None`
    pub log_path: Option<String>,
}

/// PTY 事件循环的输入指令。
pub(crate) enum Cmd {
    Data(Vec<u8>),
    Resize(u32, u32),
    Close,
}

pub struct SshState {
    /// 一条 SSH 连接上挂多个通道：pty-shell 给终端、sftp subsystem 给文件面板
    pub(crate) sessions: Mutex<HashMap<String, SessionEntry>>,
    /// 已打开的 SFTP 通道（或失败原因），key 与会话 id 一致
    pub(crate) sftp: Mutex<HashMap<String, sftp::Slot>>,
    /// 端口转发：外层 key 是会话 id，内层是转发 id
    pub(crate) forwards: Mutex<HashMap<String, HashMap<String, forward::ForwardEntry>>>,
    /// `-R` 的端口映射，与 `ClientHandler` 持有同一个 `Arc`，回调里靠它找本地目标
    pub(crate) remotes: Mutex<HashMap<String, RemoteTargets>>,
    /// 资源监控的上次样本：CPU 与网卡是累计量，要靠前后两次做差才能得到占比与速率
    pub(crate) sysmon: Mutex<HashMap<String, Prev>>,
    /// 待回答的交互式认证提问：票据 id → 等待前端的发送端。
    /// `None` 表示用户取消，认证立即失败而不是空等。
    auth_replies: Mutex<HashMap<String, oneshot::Sender<Option<Vec<String>>>>>,
    known_path: PathBuf,
}

pub(crate) struct SessionEntry {
    tx: mpsc::Sender<Cmd>,
    /// 转发通道要用它开 `direct-tcpip`，所以连接句柄必须跟着会话一起活着。
    /// 用 `RwLock` 是因为 `-R` 的 `tcpip_forward` 要 `&mut`，其余调用都是 `&self`，读锁之间可并发。
    handle: Arc<RwLock<client::Handle<ClientHandler>>>,
}

impl Default for SshState {
    fn default() -> Self {
        Self {
            sessions: Mutex::new(HashMap::new()),
            sftp: Mutex::new(HashMap::new()),
            forwards: Mutex::new(HashMap::new()),
            remotes: Mutex::new(HashMap::new()),
            sysmon: Mutex::new(HashMap::new()),
            auth_replies: Mutex::new(HashMap::new()),
            known_path: known_hosts::default_path(),
        }
    }
}

impl SshState {
    pub(crate) fn sender(&self, id: &str) -> Option<mpsc::Sender<Cmd>> {
        self.sessions.lock().ok()?.get(id).map(|e| e.tx.clone())
    }

    /// 写入 `known_hosts` 的路径，供设置面板展示
    pub(crate) fn known_path(&self) -> &PathBuf {
        &self.known_path
    }

    pub(crate) fn slot_of(&self, id: &str) -> Option<sftp::Slot> {
        self.sftp.lock().ok()?.get(id).cloned()
    }

    pub(crate) fn set_slot(&self, id: &str, slot: sftp::Slot) {
        if let Ok(mut map) = self.sftp.lock() {
            map.insert(id.to_string(), slot);
        }
    }

    pub(crate) fn drop_sftp(&self, id: &str) {
        if let Ok(mut map) = self.sftp.lock() {
            map.remove(id);
        }
    }

    /// 取会话对应的连接句柄，端口转发靠它在同一条连接上开通道。
    pub(crate) fn handle(&self, id: &str) -> AppResult<Arc<RwLock<client::Handle<ClientHandler>>>> {
        self.sessions
            .lock()
            .map_err(|_| AppError::other("会话表锁定失败"))?
            .get(id)
            .map(|e| e.handle.clone())
            .ok_or_else(|| AppError::not_connected("会话不存在或已关闭"))
    }

    pub(crate) fn add_forward(&self, session_id: &str, entry: forward::ForwardEntry) {
        if let Ok(mut map) = self.forwards.lock() {
            map.entry(session_id.to_string())
                .or_default()
                .insert(entry.rule.id.clone(), entry);
        }
    }

    pub(crate) fn has_forward(&self, session_id: &str, forward_id: &str) -> bool {
        self.forwards.lock().is_ok_and(|m| {
            m.get(session_id)
                .is_some_and(|g| g.contains_key(forward_id))
        })
    }

    /// 取出一条转发：本地监听随 entry 一起停，远程监听的取消交给调用方（需要 async）。
    pub(crate) fn take_forward(&self, forward_id: &str) -> AppResult<forward::ForwardEntry> {
        let mut map = self
            .forwards
            .lock()
            .map_err(|_| AppError::other("转发表锁定失败"))?;
        let mut found = None;
        for group in map.values_mut() {
            if let Some(entry) = group.remove(forward_id) {
                found = Some(entry);
                break;
            }
        }
        found.ok_or_else(|| AppError::other("该转发不存在或已停止"))
    }

    pub(crate) fn list_forwards(&self, session_id: &str) -> Vec<forward::ForwardRule> {
        self.forwards
            .lock()
            .ok()
            .and_then(|m| {
                m.get(session_id)
                    .map(|g| g.values().map(|e| e.rule.clone()).collect())
            })
            .unwrap_or_default()
    }

    /// 会话断开时连带收掉转发，避免监听端口一直挂着却没人负责。
    pub(crate) fn drop_forwards(&self, session_id: &str) {
        if let Ok(mut map) = self.forwards.lock() {
            if let Some(group) = map.remove(session_id) {
                for (_, entry) in group {
                    entry.stop_local();
                }
            }
        }
    }

    /// 连接建立时把本次连接专用的远端转发表挂到会话上。
    pub(crate) fn set_remotes(&self, session_id: &str, targets: RemoteTargets) {
        if let Ok(mut map) = self.remotes.lock() {
            map.insert(session_id.to_string(), targets);
        }
    }

    pub(crate) fn remotes_of(&self, session_id: &str) -> AppResult<RemoteTargets> {
        self.remotes
            .lock()
            .map_err(|_| AppError::other("远端转发表锁定失败"))?
            .get(session_id)
            .cloned()
            .ok_or_else(|| AppError::not_connected("会话不存在或已关闭"))
    }

    pub(crate) fn drop_remotes(&self, session_id: &str) {
        if let Ok(mut map) = self.remotes.lock() {
            map.remove(session_id);
        }
    }

    /// 取走上次的采样样本：取出即清空，两次采样自然串行，区间不会算重。
    pub(crate) fn take_prev_sample(&self, session_id: &str) -> Option<Prev> {
        self.sysmon.lock().ok()?.remove(session_id)
    }

    pub(crate) fn set_prev_sample(&self, session_id: &str, prev: Prev) {
        if let Ok(mut map) = self.sysmon.lock() {
            map.insert(session_id.to_string(), prev);
        }
    }

    pub(crate) fn drop_prev_sample(&self, session_id: &str) {
        if let Ok(mut map) = self.sysmon.lock() {
            map.remove(session_id);
        }
    }

    /// 登记一次待回答的认证提问：返回票据与等待端。
    ///
    /// 票据由后端生成而不是让前端编：认证是串行发生的，同一张弹窗可能连着
    /// 问两轮（密码 + 验证码），用后端票据才能保证答案落回正确的那一轮。
    pub(crate) fn park_auth(&self) -> AppResult<(String, oneshot::Receiver<Option<Vec<String>>>)> {
        let (tx, rx) = oneshot::channel();
        let id = uuid::Uuid::new_v4().to_string();
        self.auth_replies
            .lock()
            .map_err(|_| AppError::other("认证提问表锁定失败"))?
            .insert(id.clone(), tx);
        Ok((id, rx))
    }

    /// 前端的回答；`None` 是用户取消。票据只能兑一次，重复提交返回错误。
    pub(crate) fn answer_auth(&self, id: &str, responses: Option<Vec<String>>) -> AppResult<()> {
        let tx = self
            .auth_replies
            .lock()
            .map_err(|_| AppError::other("认证提问表锁定失败"))?
            .remove(id)
            .ok_or_else(|| AppError::other("这次认证提问已经结束"))?;
        tx.send(responses)
            .map_err(|_| AppError::other("连接已关闭，回答无处可送"))
    }

    /// 放弃一次提问（超时、断连）：把票据摘掉，避免留下无主的发送端。
    pub(crate) fn drop_auth(&self, id: &str) {
        if let Ok(mut map) = self.auth_replies.lock() {
            map.remove(id);
        }
    }
}

// ---------------------------------------------------------------- 连接阶段

/// 客户端配置：主动保活，不靠服务端空闲超时踢人。
fn client_config() -> Arc<client::Config> {
    Arc::new(client::Config {
        inactivity_timeout: None,
        keepalive_interval: Some(KEEPALIVE_INTERVAL),
        keepalive_max: KEEPALIVE_MAX_MISSED,
        ..Default::default()
    })
}

/// 一次握手要往下带的参数：指纹确认与 agent 转发都要交给 `ClientHandler`。
struct Handshake {
    accept_fingerprint: Option<String>,
    forward_agent: bool,
    /// 最终目标带 sink（转发失败写事件日志）；中途跳板机不带
    sink: Option<Arc<dyn EventSink>>,
}

/// 每台主机一份 TOFU 校验器：指纹按 `host:port` 读 `known_hosts`。
fn handler_for(
    state: &SshState,
    host: &str,
    port: u16,
    hs: &Handshake,
    outcome: &Arc<Mutex<Option<KeyOutcome>>>,
    remote: &RemoteTargets,
) -> ClientHandler {
    ClientHandler {
        hostkey: known_hosts::host_key(host, port),
        known_path: state.known_path.clone(),
        // 每次握手现取：用户可能在应用运行期间装了 OpenSSH、有了这份文件
        system_path: known_hosts::system_path(),
        accept_fingerprint: hs.accept_fingerprint.clone(),
        forward_agent: hs.forward_agent,
        sink: hs.sink.clone(),
        outcome: outcome.clone(),
        remote: remote.clone(),
    }
}

/// 把握手错误翻成结构化错误：主机密钥问题要让前端能弹确认框。
fn connect_error(
    outcome: &Arc<Mutex<Option<KeyOutcome>>>,
    host: &str,
    port: u16,
    err: &russh::Error,
) -> AppError {
    let recorded = outcome.lock().ok().and_then(|g| g.clone());
    match recorded {
        Some(o) if o.state == KeyState::Unknown => AppError::HostKeyUnknown {
            host: host.to_string(),
            port,
            fingerprint: o.fingerprint,
            key_type: o
                .openssh
                .split_whitespace()
                .next()
                .unwrap_or("unknown")
                .to_string(),
        },
        Some(o) if o.state == KeyState::Mismatch => AppError::HostKeyMismatch {
            host: host.to_string(),
            port,
            fingerprint: o.fingerprint,
            stored_fingerprint: o.stored_fingerprint,
        },
        _ => AppError::other(format!("连接失败：{err}")),
    }
}

fn timeout_error(host: &str, port: u16) -> AppError {
    AppError::other(format!(
        "连接 {host}:{port} 超时：{} 秒内未建立连接，检查网络、端口或防火墙",
        CONNECT_TIMEOUT.as_secs()
    ))
}

/// 直连一台主机（带超时）。
async fn open_direct(
    state: &SshState,
    host: &str,
    port: u16,
    hs: &Handshake,
    outcome: &Arc<Mutex<Option<KeyOutcome>>>,
    remote: &RemoteTargets,
) -> AppResult<client::Handle<ClientHandler>> {
    let handler = handler_for(state, host, port, hs, outcome, remote);
    let addr = (host.to_string(), port);
    match tokio::time::timeout(
        CONNECT_TIMEOUT,
        client::connect(client_config(), addr, handler),
    )
    .await
    {
        Err(_) => Err(timeout_error(host, port)),
        Ok(Err(e)) => Err(connect_error(outcome, host, port, &e)),
        Ok(Ok(handle)) => Ok(handle),
    }
}

/// 在任意已就绪的字节流上跑 SSH 握手（SOCKS5 代理、跳板机通道都走这里）。
async fn open_via_stream<R>(
    state: &SshState,
    host: &str,
    port: u16,
    hs: &Handshake,
    outcome: &Arc<Mutex<Option<KeyOutcome>>>,
    remote: &RemoteTargets,
    stream: R,
) -> AppResult<client::Handle<ClientHandler>>
where
    R: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let handler = handler_for(state, host, port, hs, outcome, remote);
    match tokio::time::timeout(
        CONNECT_TIMEOUT,
        client::connect_stream(client_config(), stream, handler),
    )
    .await
    {
        Err(_) => Err(timeout_error(host, port)),
        Ok(Err(e)) => Err(connect_error(outcome, host, port, &e)),
        Ok(Ok(handle)) => Ok(handle),
    }
}

/// 按 `proxy` 选择底层流：直连、SOCKS5 代理或跳板机。
async fn open_any(
    state: &SshState,
    opts: &ConnectOpts,
    sink: &Arc<dyn EventSink>,
    outcome: &Arc<Mutex<Option<KeyOutcome>>>,
    remote: &RemoteTargets,
) -> AppResult<client::Handle<ClientHandler>> {
    let hs = Handshake {
        accept_fingerprint: opts.accept_fingerprint.clone(),
        forward_agent: opts.forward_agent,
        sink: Some(sink.clone()),
    };
    match opts.proxy.as_ref() {
        None | Some(ProxySpec::Direct) => {
            open_direct(state, &opts.host, opts.port, &hs, outcome, remote).await
        }
        Some(ProxySpec::Socks5 { host, port }) => {
            let stream = proxy::socks5_stream(host, *port, &opts.host, opts.port).await?;
            open_via_stream(state, &opts.host, opts.port, &hs, outcome, remote, stream).await
        }
        Some(ProxySpec::Jump { .. }) => open_via_jump(state, opts, sink, outcome, remote).await,
        Some(ProxySpec::Chain { hops }) => {
            open_via_chain(state, opts, hops, sink, outcome, remote).await
        }
    }
}

/// 一跳的认证参数：按这一跳自己的认证方式覆盖，其余取这一跳自己的。
/// `password` 强制密码 / 键盘交互并清掉私钥；`key` 强制私钥（必须填路径）；
/// `agent` 强制系统 ssh-agent；`inherit` / 缺省沿用目标会话的 agent 开关（旧行为）。
fn hop_opts(hop: &HopSpec, target: &ConnectOpts) -> AppResult<ConnectOpts> {
    let mode = hop.auth_type.as_deref().unwrap_or("inherit");
    let (use_agent, key_path, key_passphrase, password) = match mode {
        // 显式选了 agent / 私钥就只走那条路，不拿旁边残留的密码兜底
        "agent" => (true, None, None, String::new()),
        "password" => (false, None, None, hop.password.clone()),
        "key" => {
            if hop
                .key_path
                .as_deref()
                .map(str::trim)
                .map_or(true, str::is_empty)
            {
                return Err(AppError::other(format!(
                    "跳板机 {} 选择私钥认证，但没有填写私钥路径",
                    hop_label(hop)
                )));
            }
            (
                false,
                hop.key_path.clone(),
                hop.key_passphrase.clone(),
                String::new(),
            )
        }
        "inherit" | "" => (
            target.use_agent,
            hop.key_path.clone(),
            hop.key_passphrase.clone(),
            hop.password.clone(),
        ),
        other => {
            return Err(AppError::other(format!(
                "跳板机 {} 的认证方式无效：{other}",
                hop_label(hop)
            )));
        }
    };
    Ok(ConnectOpts {
        host: hop.host.clone(),
        port: hop.port,
        user: hop.user.clone(),
        password,
        key_path,
        key_passphrase,
        accept_fingerprint: target.accept_fingerprint.clone(),
        cols: target.cols,
        rows: target.rows,
        use_agent,
        // 转发只对最终会话有用；跳板机只过路，不把本机 agent 暴露给它
        forward_agent: false,
        proxy: None,
        client_id: target.client_id.clone(),
        // 跳板机不记日志：它只是过路，记下来也没有终端可对应
        log_name: None,
    })
}

/// 主机密钥结果是一块共享的「最近一次握手结论」，换下一跳前清掉，
/// 免得某一跳在密钥检查之前就失败时，把上一跳的结论当成自己的报出去。
fn clear_outcome(outcome: &Arc<Mutex<Option<KeyOutcome>>>) {
    if let Ok(mut guard) = outcome.lock() {
        *guard = None;
    }
}

/// 多跳链：从本机直连第一跳，之后每一跳都从上一条 SSH 通道里 `direct-tcpip` 出去。
async fn open_via_chain(
    state: &SshState,
    opts: &ConnectOpts,
    hops: &[HopSpec],
    sink: &Arc<dyn EventSink>,
    outcome: &Arc<Mutex<Option<KeyOutcome>>>,
    remote: &RemoteTargets,
) -> AppResult<client::Handle<ClientHandler>> {
    let Some((first, rest)) = hops.split_first() else {
        return Err(AppError::other("跳板链是空的：至少需要一跳"));
    };

    clear_outcome(outcome);
    // 链上的每一跳只过路，不转发 agent；只有最终目标那条握手带上用户的选择
    let hop_hs = Handshake {
        accept_fingerprint: opts.accept_fingerprint.clone(),
        forward_agent: false,
        sink: None,
    };
    let mut handle = open_direct(state, &first.host, first.port, &hop_hs, outcome, remote).await?;
    let first_opts = hop_opts(first, opts)?;
    authenticate(&mut handle, &first_opts, state, sink)
        .await
        .map_err(|e| AppError::other(format!("第一跳 {} 认证失败：{e}", hop_label(first))))?;

    for (idx, hop) in rest.iter().enumerate() {
        let channel = handle
            .channel_open_direct_tcpip(hop.host.clone(), u32::from(hop.port), "127.0.0.1", 0)
            .await
            .map_err(|e| {
                AppError::other(format!(
                    "第 {} 跳无法连到 {}：{e}（检查上一跳能否访问该地址）",
                    idx + 1,
                    hop_label(hop)
                ))
            })?;
        clear_outcome(outcome);
        let mut next = open_via_stream(
            state,
            &hop.host,
            hop.port,
            &hop_hs,
            outcome,
            remote,
            channel.into_stream(),
        )
        .await?;
        let hop_connect = hop_opts(hop, opts)?;
        authenticate(&mut next, &hop_connect, state, sink)
            .await
            .map_err(|e| {
                AppError::other(format!(
                    "第 {} 跳 {} 认证失败：{e}",
                    idx + 1,
                    hop_label(hop)
                ))
            })?;
        handle = next;
    }

    let channel = handle
        .channel_open_direct_tcpip(opts.host.clone(), u32::from(opts.port), "127.0.0.1", 0)
        .await
        .map_err(|e| {
            AppError::other(format!(
                "最后一跳无法连到目标 {}:{}：{e}",
                opts.host, opts.port
            ))
        })?;
    clear_outcome(outcome);
    let target_hs = Handshake {
        accept_fingerprint: opts.accept_fingerprint.clone(),
        forward_agent: opts.forward_agent,
        sink: Some(sink.clone()),
    };
    open_via_stream(
        state,
        &opts.host,
        opts.port,
        &target_hs,
        outcome,
        remote,
        channel.into_stream(),
    )
    .await
}

/// 逐跳连接测试的一个阶段结果。
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ProbeStage {
    pub label: String,
    pub ok: bool,
    pub detail: String,
}

/// 逐跳连接测试结果：不建 PTY、不登记会话，只验证每一跳连通与认证。
#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ProbeResult {
    pub ok: bool,
    pub stages: Vec<ProbeStage>,
    pub error: Option<String>,
}

fn probe_stage(label: impl Into<String>, ok: bool, detail: impl Into<String>) -> ProbeStage {
    ProbeStage {
        label: label.into(),
        ok,
        detail: detail.into(),
    }
}

/// 逐跳连接测试：按真实连接同样的底层路径走一遍，但不申请 PTY、不登记会话。
/// 每一跳分别记录「连接 / 认证」耗时与失败原因，失败后立即停止并返回已走完的阶段。
// 分支虽然多但每条路径都是顺序的「计时 → 记阶段」，拆开反而不好对照真实链路。
#[allow(clippy::too_many_lines)]
pub(crate) async fn probe(
    state: &SshState,
    sink: Arc<dyn EventSink>,
    opts: ConnectOpts,
) -> ProbeResult {
    let outcome: Arc<Mutex<Option<KeyOutcome>>> = Arc::new(Mutex::new(None));
    let remote: RemoteTargets = Arc::new(Mutex::new(HashMap::new()));
    let mut stages: Vec<ProbeStage> = Vec::new();

    let result: AppResult<()> = async {
        let hop_hs = Handshake {
            accept_fingerprint: opts.accept_fingerprint.clone(),
            forward_agent: false,
            sink: None,
        };
        match opts.proxy.as_ref() {
            None | Some(ProxySpec::Direct) => {
                let t = Instant::now();
                let mut handle =
                    open_direct(state, &opts.host, opts.port, &hop_hs, &outcome, &remote)
                        .await
                        .inspect_err(|e| {
                            stages.push(probe_stage(
                                format!("连接目标 {}:{}", opts.host, opts.port),
                                false,
                                e.to_string(),
                            ));
                        })?;
                stages.push(probe_stage(
                    format!("连接目标 {}:{}", opts.host, opts.port),
                    true,
                    format!("{} ms", t.elapsed().as_millis()),
                ));
                let t = Instant::now();
                authenticate(&mut handle, &opts, state, &sink)
                    .await
                    .inspect_err(|e| {
                        stages.push(probe_stage("目标认证", false, e.to_string()));
                    })?;
                stages.push(probe_stage(
                    "目标认证",
                    true,
                    format!("{} ms", t.elapsed().as_millis()),
                ));
            }
            Some(ProxySpec::Socks5 { host, port }) => {
                let t = Instant::now();
                let stream = proxy::socks5_stream(host, *port, &opts.host, opts.port)
                    .await
                    .inspect_err(|e| {
                        stages.push(probe_stage(
                            format!("连接 SOCKS5 代理 {host}:{port}"),
                            false,
                            e.to_string(),
                        ));
                    })?;
                stages.push(probe_stage(
                    format!("连接 SOCKS5 代理 {host}:{port}"),
                    true,
                    format!("{} ms", t.elapsed().as_millis()),
                ));
                let hs = Handshake {
                    accept_fingerprint: opts.accept_fingerprint.clone(),
                    forward_agent: false,
                    sink: Some(sink.clone()),
                };
                let t = Instant::now();
                let mut handle =
                    open_via_stream(state, &opts.host, opts.port, &hs, &outcome, &remote, stream)
                        .await
                        .inspect_err(|e| {
                            stages.push(probe_stage(
                                format!("目标 SSH 握手 {}:{}", opts.host, opts.port),
                                false,
                                e.to_string(),
                            ));
                        })?;
                stages.push(probe_stage(
                    format!("目标 SSH 握手 {}:{}", opts.host, opts.port),
                    true,
                    format!("{} ms", t.elapsed().as_millis()),
                ));
                let t = Instant::now();
                authenticate(&mut handle, &opts, state, &sink)
                    .await
                    .inspect_err(|e| {
                        stages.push(probe_stage("目标认证", false, e.to_string()));
                    })?;
                stages.push(probe_stage(
                    "目标认证",
                    true,
                    format!("{} ms", t.elapsed().as_millis()),
                ));
            }
            Some(ProxySpec::Jump {
                host,
                port,
                user,
                password,
                key_path,
                key_passphrase,
                auth_type,
                ..
            }) => {
                let hop = HopSpec {
                    host: host.clone(),
                    port: *port,
                    user: user.clone(),
                    password: password.clone(),
                    key_path: key_path.clone(),
                    key_passphrase: key_passphrase.clone(),
                    save_password: false,
                    auth_type: auth_type.clone(),
                };
                probe_hops_and_target(
                    state,
                    &opts,
                    &[hop],
                    &sink,
                    &hop_hs,
                    &outcome,
                    &remote,
                    &mut stages,
                )
                .await?;
            }
            Some(ProxySpec::Chain { hops }) => {
                probe_hops_and_target(
                    state,
                    &opts,
                    hops,
                    &sink,
                    &hop_hs,
                    &outcome,
                    &remote,
                    &mut stages,
                )
                .await?;
            }
        }
        Ok(())
    }
    .await;

    let error = result.err().map(|e| e.to_string());
    ProbeResult {
        ok: error.is_none(),
        stages,
        error,
    }
}

#[allow(clippy::too_many_arguments)]
async fn probe_hops_and_target(
    state: &SshState,
    opts: &ConnectOpts,
    hops: &[HopSpec],
    sink: &Arc<dyn EventSink>,
    hop_hs: &Handshake,
    outcome: &Arc<Mutex<Option<KeyOutcome>>>,
    remote: &RemoteTargets,
    stages: &mut Vec<ProbeStage>,
) -> AppResult<()> {
    let prev = probe_hops(state, opts, hops, sink, hop_hs, outcome, remote, stages).await?;
    probe_target(state, opts, &prev, sink, outcome, remote, stages).await
}

#[allow(clippy::too_many_arguments)]
async fn probe_hops(
    state: &SshState,
    opts: &ConnectOpts,
    hops: &[HopSpec],
    sink: &Arc<dyn EventSink>,
    hop_hs: &Handshake,
    outcome: &Arc<Mutex<Option<KeyOutcome>>>,
    remote: &RemoteTargets,
    stages: &mut Vec<ProbeStage>,
) -> AppResult<client::Handle<ClientHandler>> {
    let mut handle: Option<client::Handle<ClientHandler>> = None;
    for (idx, hop) in hops.iter().enumerate() {
        let tag = format!("第 {} 跳 {}@{}:{}", idx + 1, hop.user, hop.host, hop.port);
        let t = Instant::now();
        let mut next = if let Some(prev) = handle.as_ref() {
            let channel = prev
                .channel_open_direct_tcpip(hop.host.clone(), u32::from(hop.port), "127.0.0.1", 0)
                .await
                .map_err(|e| {
                    let msg = format!("上一跳无法转发到 {}: {e}", hop_label(hop));
                    stages.push(probe_stage(format!("{tag} 连接"), false, msg.clone()));
                    AppError::other(msg)
                })?;
            clear_outcome(outcome);
            open_via_stream(
                state,
                &hop.host,
                hop.port,
                hop_hs,
                outcome,
                remote,
                channel.into_stream(),
            )
            .await
            .inspect_err(|e| {
                stages.push(probe_stage(format!("{tag} 连接"), false, e.to_string()));
            })?
        } else {
            clear_outcome(outcome);
            open_direct(state, &hop.host, hop.port, hop_hs, outcome, remote)
                .await
                .inspect_err(|e| {
                    stages.push(probe_stage(format!("{tag} 连接"), false, e.to_string()));
                })?
        };
        stages.push(probe_stage(
            format!("{tag} 连接"),
            true,
            format!("{} ms", t.elapsed().as_millis()),
        ));

        let t = Instant::now();
        let hop_connect = hop_opts(hop, opts)?;
        authenticate(&mut next, &hop_connect, state, sink)
            .await
            .inspect_err(|e| {
                stages.push(probe_stage(format!("{tag} 认证"), false, e.to_string()));
            })?;
        stages.push(probe_stage(
            format!("{tag} 认证"),
            true,
            format!("{} ms", t.elapsed().as_millis()),
        ));
        handle = Some(next);
    }
    handle.ok_or_else(|| AppError::other("跳板链是空的：至少需要一跳"))
}

#[allow(clippy::too_many_arguments)]
async fn probe_target(
    state: &SshState,
    opts: &ConnectOpts,
    prev: &client::Handle<ClientHandler>,
    sink: &Arc<dyn EventSink>,
    outcome: &Arc<Mutex<Option<KeyOutcome>>>,
    remote: &RemoteTargets,
    stages: &mut Vec<ProbeStage>,
) -> AppResult<()> {
    let label = format!("转发到目标 {}:{}", opts.host, opts.port);
    let t = Instant::now();
    let channel = prev
        .channel_open_direct_tcpip(opts.host.clone(), u32::from(opts.port), "127.0.0.1", 0)
        .await
        .map_err(|e| {
            let msg = format!("最后一跳无法转发到 {}:{}: {e}", opts.host, opts.port);
            stages.push(probe_stage(label.clone(), false, msg.clone()));
            AppError::other(msg)
        })?;
    stages.push(probe_stage(
        label,
        true,
        format!("{} ms", t.elapsed().as_millis()),
    ));

    clear_outcome(outcome);
    let hs = Handshake {
        accept_fingerprint: opts.accept_fingerprint.clone(),
        forward_agent: false,
        sink: Some(sink.clone()),
    };
    let label = format!("目标 SSH 握手 {}:{}", opts.host, opts.port);
    let t = Instant::now();
    let mut target = open_via_stream(
        state,
        &opts.host,
        opts.port,
        &hs,
        outcome,
        remote,
        channel.into_stream(),
    )
    .await
    .inspect_err(|e| {
        stages.push(probe_stage(label.clone(), false, e.to_string()));
    })?;
    stages.push(probe_stage(
        label,
        true,
        format!("{} ms", t.elapsed().as_millis()),
    ));

    let t = Instant::now();
    authenticate(&mut target, opts, state, sink)
        .await
        .inspect_err(|e| {
            stages.push(probe_stage("目标认证", false, e.to_string()));
        })?;
    stages.push(probe_stage(
        "目标认证",
        true,
        format!("{} ms", t.elapsed().as_millis()),
    ));
    Ok(())
}

fn hop_label(hop: &HopSpec) -> String {
    format!("{}@{}:{}", hop.user, hop.host, hop.port)
}

/// 跳板机：先按普通 SSH 登上去，再从它开一条 `direct-tcpip` 到目标，把通道当成 socket。
async fn open_via_jump(
    state: &SshState,
    opts: &ConnectOpts,
    sink: &Arc<dyn EventSink>,
    outcome: &Arc<Mutex<Option<KeyOutcome>>>,
    remote: &RemoteTargets,
) -> AppResult<client::Handle<ClientHandler>> {
    let Some(ProxySpec::Jump {
        host,
        port,
        user,
        password,
        key_path,
        key_passphrase,
        auth_type,
        ..
    }) = opts.proxy.as_ref()
    else {
        return Err(AppError::other("内部错误：跳板机参数缺失"));
    };

    let jump_hs = Handshake {
        accept_fingerprint: opts.accept_fingerprint.clone(),
        forward_agent: false,
        sink: None,
    };
    let mut jump = open_direct(state, host, *port, &jump_hs, outcome, remote).await?;
    let hop = HopSpec {
        host: host.clone(),
        port: *port,
        user: user.clone(),
        password: password.clone(),
        key_path: key_path.clone(),
        key_passphrase: key_passphrase.clone(),
        save_password: false,
        auth_type: auth_type.clone(),
    };
    let jump_opts = hop_opts(&hop, opts)?;
    authenticate(&mut jump, &jump_opts, state, sink)
        .await
        .map_err(|e| AppError::other(format!("跳板机 {host}:{port} 认证失败：{e}")))?;

    let channel = jump
        .channel_open_direct_tcpip(opts.host.clone(), u32::from(opts.port), "127.0.0.1", 0)
        .await
        .map_err(|e| {
            AppError::other(format!(
                "跳板机 {host}:{port} 无法连到 {}:{}：{e}",
                opts.host, opts.port
            ))
        })?;

    // 通道自己持有发送端：跳板机句柄在这里 drop 掉，连接照样能用
    clear_outcome(outcome);
    let target_hs = Handshake {
        accept_fingerprint: opts.accept_fingerprint.clone(),
        forward_agent: opts.forward_agent,
        sink: Some(sink.clone()),
    };
    open_via_stream(
        state,
        &opts.host,
        opts.port,
        &target_hs,
        outcome,
        remote,
        channel.into_stream(),
    )
    .await
}

/// 认证阶段：agent → 私钥 → 密码 → 交互式（OTP / 2FA）。
///
/// keyboard-interactive 放在最后：它通常就是「口令 + 一次性验证码」，
/// 服务器若接受纯密码，前一步就结束了；只有密码被拒、或只过了第一因子时，
/// 才需要把服务端抛出的问题转给用户。
async fn authenticate(
    handle: &mut client::Handle<ClientHandler>,
    opts: &ConnectOpts,
    state: &SshState,
    sink: &Arc<dyn EventSink>,
) -> AppResult<()> {
    if opts.use_agent {
        return authenticate_agent(handle, opts, state, sink).await;
    }

    let key_path = opts
        .key_path
        .as_deref()
        .map(str::trim)
        .filter(|p| !p.is_empty());

    if let Some(path) = key_path {
        let passphrase = opts.key_passphrase.as_deref().filter(|p| !p.is_empty());
        let key = load_secret_key(path, passphrase)
            .map_err(|e| AppError::other(format!("读取私钥失败：{e}")))?;
        // RSA 私钥要挑服务器支持的最强哈希，否则老服务器会直接拒绝
        let hash = if key.algorithm().is_rsa() {
            handle
                .best_supported_rsa_hash()
                .await
                .ok()
                .flatten()
                .flatten()
                .or(Some(HashAlg::Sha256))
        } else {
            None
        };
        let auth = handle
            .authenticate_publickey(
                opts.user.clone(),
                PrivateKeyWithHashAlg::new(Arc::new(key), hash),
            )
            .await
            .map_err(|e| AppError::other(format!("私钥认证失败：{e}")))?;
        if auth.success() {
            return Ok(());
        }
        // 私钥只是过了第一因子（`AuthenticationMethods publickey,password`）：
        // 服务端把剩下的方法放在 `remaining_methods` 里，必须换方法把流程走完；
        // 重复提交同一把私钥只会被拒。
        if let client::AuthResult::Failure {
            remaining_methods,
            partial_success: true,
        } = auth
        {
            return finish_second_factor(handle, opts, state, sink, &remaining_methods).await;
        }
        return Err(AppError::other(
            "认证失败：服务器拒绝了该私钥（确认公钥已加入 authorized_keys）",
        ));
    }

    let auth = handle
        .authenticate_password(opts.user.clone(), opts.password.clone())
        .await
        .map_err(|e| AppError::other(format!("认证失败：{e}")))?;
    if auth.success() {
        return Ok(());
    }

    // 密码被拒不代表没戏：只开 keyboard-interactive 的机器（禁密码 + 强 2FA）
    // 全靠这一步。失败时把两段原因都带上，用户才知道是该改密码还是该换认证方式。
    match authenticate_interactive(handle, opts, state, sink).await {
        Ok(()) => Ok(()),
        Err(e) => Err(AppError::other(format!("认证失败：{e}"))),
    }
}

/// 完成公钥之后的第二因子（两步认证）。
///
/// 服务器要求 `publickey,password` 时，公钥验过后返回 `partial_success`，
/// 下一步可用方法列在 `remaining_methods` 里。优先直接提交密码（与 OpenSSH
/// 的语义一致），没有再走 keyboard-interactive（OTP / 二次口令）。
/// 两者都不允许时给出能指导操作的错误，而不是笼统的「认证失败」。
async fn finish_second_factor(
    handle: &mut client::Handle<ClientHandler>,
    opts: &ConnectOpts,
    state: &SshState,
    sink: &Arc<dyn EventSink>,
    remaining: &[MethodKind],
) -> AppResult<()> {
    let wants_password = remaining.contains(&MethodKind::Password);
    let wants_interactive = remaining.contains(&MethodKind::KeyboardInteractive);

    // 只剩 publickey：说明第一因子就被拒了，不是两步认证
    if !wants_password && !wants_interactive {
        return Err(AppError::other(
            "认证失败：服务器拒绝了该私钥（确认公钥已加入 authorized_keys）",
        ));
    }

    if wants_password {
        if opts.password.is_empty() && !wants_interactive {
            return Err(AppError::other(
                "服务器要求两步认证：私钥已通过，还需要密码。请在连接栏的密码框填入后重试",
            ));
        }
        if !opts.password.is_empty() {
            let auth = handle
                .authenticate_password(opts.user.clone(), opts.password.clone())
                .await
                .map_err(|e| AppError::other(format!("两步认证的密码提交失败：{e}")))?;
            if auth.success() {
                return Ok(());
            }
        }
    }

    if wants_interactive {
        return authenticate_interactive(handle, opts, state, sink)
            .await
            .map_err(|e| AppError::other(format!("两步认证未完成：{e}")));
    }

    Err(AppError::other(
        "两步认证未完成：私钥已通过，但密码被拒绝（确认登录密码）",
    ))
}

/// 交互式认证：服务端逐轮抛问题，前端弹窗收答案，直到成功或失败。
///
/// 一轮可能有多条问题（例如「密码」+「验证码」），也可能一条都没有 ——
/// 后者仍要回一个空答案把流程推进下去，不能当成结束。
async fn authenticate_interactive(
    handle: &mut client::Handle<ClientHandler>,
    opts: &ConnectOpts,
    state: &SshState,
    sink: &Arc<dyn EventSink>,
) -> AppResult<()> {
    let mut reply = handle
        .authenticate_keyboard_interactive_start(opts.user.clone(), None::<String>)
        .await
        .map_err(|e| AppError::other(format!("服务器未提供交互式认证：{e}")))?;

    loop {
        match reply {
            client::KeyboardInteractiveAuthResponse::Success => return Ok(()),
            client::KeyboardInteractiveAuthResponse::Failure { .. } => {
                return Err(AppError::other(
                    "用户名或密码错误，交互式认证也被拒绝（确认账号与验证码）",
                ));
            }
            client::KeyboardInteractiveAuthResponse::InfoRequest {
                name,
                instructions,
                prompts,
            } => {
                let (request_id, rx) = state.park_auth()?;
                sink.auth_prompt(AuthPrompt {
                    request_id: request_id.clone(),
                    client_id: opts.client_id.clone(),
                    host: opts.host.clone(),
                    port: opts.port,
                    user: opts.user.clone(),
                    name,
                    instructions,
                    prompts: prompts
                        .iter()
                        .map(|p| AuthPromptItem {
                            text: p.prompt.clone(),
                            echo: p.echo,
                        })
                        .collect(),
                });

                let responses = match timeout(AUTH_PROMPT_TIMEOUT, rx).await {
                    Err(_) => {
                        state.drop_auth(&request_id);
                        return Err(AppError::other("等待验证码输入超时，连接已放弃"));
                    }
                    Ok(Err(_)) => return Err(AppError::other("认证提问已失效，请重新连接")),
                    Ok(Ok(None)) => return Err(AppError::other("已取消输入验证码")),
                    Ok(Ok(Some(v))) => v,
                };

                reply = handle
                    .authenticate_keyboard_interactive_respond(responses)
                    .await
                    .map_err(|e| AppError::other(format!("提交验证码失败：{e}")))?;
            }
        }
    }
}

/// Windows 上 OpenSSH 的 agent 监听在这个命名管道上。
#[cfg(windows)]
const AGENT_PIPE: &str = r"\\.\pipe\openssh-ssh-agent";

/// 本机 ssh-agent 的原始字节流，用于 `ForwardAgent` 的通道桥接。
///
/// 这里不需要 agent 的协议能力（那是认证用的），只把服务端通道原样对接过去，
/// 所以取 `into_inner()` 拿到裸流。
async fn agent_stream() -> AppResult<Box<dyn AgentStream + Send + Unpin>> {
    #[cfg(unix)]
    {
        let client = AgentClient::connect_env().await.map_err(|e| {
            AppError::other(format!(
                "连接 ssh-agent 失败：{e}（确认 SSH_AUTH_SOCK 已设置）"
            ))
        })?;
        Ok(client.into_inner())
    }
    #[cfg(windows)]
    {
        let client = AgentClient::connect_named_pipe(AGENT_PIPE)
            .await
            .map_err(|e| {
                AppError::other(format!(
                    "连接 ssh-agent 失败：{e}（确认「OpenSSH Authentication Agent」服务已启动）"
                ))
            })?;
        Ok(client.into_inner())
    }
}

/// 用系统 ssh-agent 认证：把 agent 里的身份逐个试一遍，命中即停。
///
/// 私钥和口令都由 agent 保管，这里两者都不需要 —— 这也是「不想每次敲口令」
/// 最实用的解法。
async fn authenticate_agent(
    handle: &mut client::Handle<ClientHandler>,
    opts: &ConnectOpts,
    state: &SshState,
    sink: &Arc<dyn EventSink>,
) -> AppResult<()> {
    #[cfg(unix)]
    {
        let mut agent = AgentClient::connect_env().await.map_err(|e| {
            AppError::other(format!(
                "连接 ssh-agent 失败：{e}（确认 SSH_AUTH_SOCK 已设置、agent 正在运行）"
            ))
        })?;
        let keys = agent
            .request_identities()
            .await
            .map_err(|e| AppError::other(format!("读取 ssh-agent 身份失败：{e}")))?;
        try_agent_keys(handle, opts, state, sink, keys, &mut agent).await
    }
    #[cfg(windows)]
    {
        let mut agent = AgentClient::connect_named_pipe(AGENT_PIPE)
            .await
            .map_err(|e| {
                AppError::other(format!(
                    "连接 ssh-agent 失败：{e}（确认「OpenSSH Authentication Agent」服务已启动）"
                ))
            })?;
        let keys = agent
            .request_identities()
            .await
            .map_err(|e| AppError::other(format!("读取 ssh-agent 身份失败：{e}")))?;
        try_agent_keys(handle, opts, state, sink, keys, &mut agent).await
    }
}

async fn try_agent_keys<S: Signer>(
    handle: &mut client::Handle<ClientHandler>,
    opts: &ConnectOpts,
    state: &SshState,
    sink: &Arc<dyn EventSink>,
    keys: Vec<PublicKey>,
    agent: &mut S,
) -> AppResult<()> {
    if keys.is_empty() {
        return Err("ssh-agent 里没有身份：先 ssh-add 一把私钥再连".into());
    }
    let total = keys.len();
    for key in keys {
        // 某把身份的签名算法不被服务端接受时换下一把，而不是整体失败
        if let Ok(res) = handle
            .authenticate_publickey_with(opts.user.clone(), key, None, agent)
            .await
        {
            if res.success() {
                return Ok(());
            }
            // 这一步只是过了第一因子：换同一把身份重试没意义，直接做第二因子
            if let client::AuthResult::Failure {
                remaining_methods,
                partial_success: true,
            } = res
            {
                return finish_second_factor(handle, opts, state, sink, &remaining_methods).await;
            }
        }
    }
    Err(format!("ssh-agent 的 {total} 把身份都被拒绝：确认对应公钥已在 authorized_keys 里").into())
}

// ---------------------------------------------------------------- 命令

/// 在会话上开一个 `exec` 通道跑一条命令，把输出收集成字符串。
///
/// 资源采样、端口扫描都走它：不新建连接、不占用终端，输出有 `MAX_EXEC_BYTES`
/// 硬上限，超时由调用方给。远端没有这个命令时返回空串而不是报错，调用方自己
/// 判断"这段没输出"该怎么降级。
///
/// # Errors
///
/// 会话已断开、通道打不开、命令下发失败，或超过 `deadline` 没有收完。
pub(crate) async fn exec_collect(
    state: &SshState,
    id: &str,
    cmd: &str,
    deadline: Duration,
) -> AppResult<String> {
    let handle = state.handle(id)?;
    let mut channel = {
        let h = handle.read().await;
        h.channel_open_session()
            .await
            .map_err(|e| AppError::other(format!("打开命令通道失败：{e}")))?
    };

    channel
        .exec(true, cmd)
        .await
        .map_err(|e| AppError::other(format!("执行远端命令失败：{e}")))?;

    let mut out: Vec<u8> = Vec::with_capacity(8 * 1024);
    let collect = async {
        while let Some(msg) = channel.wait().await {
            match msg {
                ChannelMsg::Data { data } | ChannelMsg::ExtendedData { data, .. } => {
                    out.extend_from_slice(&data);
                    if out.len() >= MAX_EXEC_BYTES {
                        break;
                    }
                }
                ChannelMsg::Eof | ChannelMsg::Close => break,
                _ => {}
            }
        }
    };

    timeout(deadline, collect)
        .await
        .map_err(|_| AppError::other("执行远端命令超时"))?;

    Ok(String::from_utf8_lossy(&out).into_owned())
}

/// 同 [`exec_collect`]，但先把 `input` 写进通道的 stdin 再 `eof`。
///
/// 目前只有 sudo 用得上：`sudo -S` 从 stdin 读口令，`sh -s` 从 stdin 读脚本。
///
/// # Errors
///
/// 与 [`exec_collect`] 相同。
pub(crate) async fn exec_collect_stdin(
    state: &SshState,
    id: &str,
    cmd: &str,
    input: &[u8],
    deadline: Duration,
) -> AppResult<String> {
    let handle = state.handle(id)?;
    let mut channel = {
        let h = handle.read().await;
        h.channel_open_session()
            .await
            .map_err(|e| AppError::other(format!("打开命令通道失败：{e}")))?
    };

    channel
        .exec(true, cmd)
        .await
        .map_err(|e| AppError::other(format!("执行远端命令失败：{e}")))?;
    channel
        .data(input)
        .await
        .map_err(|e| AppError::other(format!("写命令通道失败：{e}")))?;
    channel
        .eof()
        .await
        .map_err(|e| AppError::other(format!("关闭命令通道失败：{e}")))?;

    let mut out: Vec<u8> = Vec::with_capacity(8 * 1024);
    let collect = async {
        while let Some(msg) = channel.wait().await {
            match msg {
                ChannelMsg::Data { data } | ChannelMsg::ExtendedData { data, .. } => {
                    out.extend_from_slice(&data);
                    if out.len() >= MAX_EXEC_BYTES {
                        break;
                    }
                }
                ChannelMsg::Eof | ChannelMsg::Close => break,
                _ => {}
            }
        }
    };

    timeout(deadline, collect)
        .await
        .map_err(|_| AppError::other("执行远端命令超时"))?;

    Ok(String::from_utf8_lossy(&out).into_owned())
}

/// sudo 通道要做的事：命令与 stdin 内容。
///
/// 为什么不拼成 `sudo -c '脚本'`：探测脚本自己带单引号（`echo '@bin'`），再包
/// 一层就得处理转义，错一个字符就是"命令失败"而不是"没有规则"。`sh -s` 从
/// stdin 读脚本，没有这层转义 —— sudo 只读第一行（读到换行就停），剩下的留给
/// sh，这是 `echo 口令 | sudo -S …` 的标准行为。
///
/// 口令里的换行一律截断：多出来的行会被 sh 当成脚本的第一句执行。
pub(crate) fn sudo_stdin(script: &str, password: &str) -> (String, Vec<u8>) {
    let pw = password.split(['\r', '\n']).next().unwrap_or_default();
    let mut input = Vec::with_capacity(pw.len() + script.len() + 2);
    input.extend_from_slice(pw.as_bytes());
    input.push(b'\n');
    input.extend_from_slice(script.as_bytes());
    if !script.ends_with('\n') {
        input.push(b'\n');
    }
    // `-p ''` 把提示串置空：不然它在非 tty 下也会往 stdout 打 `[sudo] password for x:`
    (String::from("sudo -S -p '' sh -s"), input)
}

/// 采一段只读数据：给了 sudo 口令就以 root 跑，没给就按登录用户跑。
///
/// 只用于**只读采集**。改规则、动服务这类写操作不从这里走 —— 一个只能读的
/// 通道，误用也伤不到机器。
///
/// # Errors
///
/// 通道失败、超时，或 sudo 明确拒绝（口令错、账号不在 sudoers 里）。
pub(crate) async fn exec_privileged(
    state: &SshState,
    id: &str,
    script: &str,
    sudo: Option<&str>,
    deadline: Duration,
) -> AppResult<String> {
    let Some(password) = sudo.map(str::trim).filter(|p| !p.is_empty()) else {
        return exec_collect(state, id, script, deadline).await;
    };

    let (cmd, input) = sudo_stdin(script, password);
    let out = exec_collect_stdin(state, id, &cmd, &input, deadline).await?;
    let lower = out.to_lowercase();
    if lower.contains("sorry, try again") || lower.contains("incorrect password") {
        return Err(AppError::other("sudo 口令不正确"));
    }
    if lower.contains("not in the sudoers file") {
        return Err(AppError::other(
            "这个账号没有 sudo 权限（不在 sudoers 里），换 root 账号连接",
        ));
    }
    Ok(out)
}

/// 一次性的 `exec` 结果。批量执行要区分正常输出与报错、还要看远端退出码，
/// 所以 stdout / stderr 分开收，不像 `exec_collect` 那样混成一个字符串。
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecOutput {
    pub stdout: String,
    pub stderr: String,
    /// 远端 shell 给的退出码；通道没回 `ExitStatus` 时为 -1
    pub exit_code: i32,
}

/// 建一条一次性连接、跑一条命令、收完输出就断开。
///
/// 与 `connect` 的区别：不申请 PTY、不起 shell、不登记进会话表 —— 批量执行
/// 可能同时摸十几台机器，每台都占一个标签没有意义，用完即弃。
///
/// 主机密钥仍然照常校验：未知或变更直接报错，不让"批量执行"变成绕过 TOFU 的口子。
pub(crate) async fn exec_once(
    state: &SshState,
    opts: &ConnectOpts,
    cmd: &str,
    deadline: Duration,
    sink: &Arc<dyn EventSink>,
) -> AppResult<ExecOutput> {
    let outcome: Arc<Mutex<Option<KeyOutcome>>> = Arc::new(Mutex::new(None));
    let remotes: RemoteTargets = Arc::new(Mutex::new(HashMap::new()));
    let mut handle = open_any(state, opts, sink, &outcome, &remotes).await?;
    authenticate(&mut handle, opts, state, sink).await?;

    let mut channel = handle
        .channel_open_session()
        .await
        .map_err(|e| AppError::other(format!("打开命令通道失败：{e}")))?;
    channel
        .exec(true, cmd)
        .await
        .map_err(|e| AppError::other(format!("执行远端命令失败：{e}")))?;

    let mut stdout: Vec<u8> = Vec::with_capacity(4 * 1024);
    let mut stderr: Vec<u8> = Vec::with_capacity(1024);
    let mut exit_code: i32 = -1;

    let collect = async {
        while let Some(msg) = channel.wait().await {
            match msg {
                ChannelMsg::Data { data } => {
                    stdout.extend_from_slice(&data);
                    if stdout.len() + stderr.len() >= MAX_EXEC_BYTES {
                        break;
                    }
                }
                ChannelMsg::ExtendedData { data, .. } => {
                    stderr.extend_from_slice(&data);
                    if stdout.len() + stderr.len() >= MAX_EXEC_BYTES {
                        break;
                    }
                }
                ChannelMsg::ExitStatus { exit_status } => {
                    // 退出码在协议里是 u32，实际值域只有 0-255；取 i32 是为了
                    // 用一个 -1 表示"远端没回退出码"，用 try_from 而不是 as，避免溢出语义
                    exit_code = i32::try_from(exit_status).unwrap_or(-1);
                }
                ChannelMsg::Eof | ChannelMsg::Close => break,
                _ => {}
            }
        }
    };

    timeout(deadline, collect)
        .await
        .map_err(|_| AppError::other("执行远端命令超时"))?;

    Ok(ExecOutput {
        stdout: String::from_utf8_lossy(&stdout).into_owned(),
        stderr: String::from_utf8_lossy(&stderr).into_owned(),
        exit_code,
    })
}

/// 申请 agent 转发；是否放行最终由 `ClientHandler::forward_agent` 决定。
async fn request_agent_forward(channel: &russh::Channel<Msg>, enabled: bool) {
    if enabled {
        let _ = channel.agent_forward(true).await;
    }
}

/// 会话的读写循环：读端把远端输出合包后经 `EventSink::pty_data` 送出去，
/// 写端消费 `Cmd`（键盘输入、窗口尺寸、关闭）。
///
/// 输出合包：一个 `Data` 包不急着发，先在内存里攒着 —— 攒到
/// `PTY_BATCH_BYTES` 立刻发，否则等 `PTY_BATCH_DELAY` 到期再发。敲键回显
/// 通常只有一包，最多多等 8ms；`cat` / `yes` 这类刷屏时成百上千包并成
/// 一两次 IPC，不再一包一编码一广播。
///
/// 退出前会把最后半批数据送走再发 `pty_exit`，顺序不会乱。
fn spawn_session_pump(
    mut channel: russh::Channel<Msg>,
    mut rx: mpsc::Receiver<Cmd>,
    sink: Arc<dyn EventSink>,
    id: String,
) {
    tokio::spawn(async move {
        let mut pending: Vec<u8> = Vec::with_capacity(PTY_BATCH_BYTES);
        let mut flush_at: Option<Instant> = None;

        loop {
            // flush_at 非空时才有意义；为空时给个占位值，对应分支被 precondition 关掉
            let deadline = flush_at.unwrap_or_else(Instant::now);
            tokio::select! {
                msg = channel.wait() => match msg {
                    Some(ChannelMsg::Data { data } | ChannelMsg::ExtendedData { data, .. }) => {
                        pending.extend_from_slice(&data);
                        if flush_at.is_none() {
                            flush_at = Some(Instant::now() + PTY_BATCH_DELAY);
                        }
                    }
                    Some(ChannelMsg::Eof | ChannelMsg::Close) | None => break,
                    _ => {}
                },
                cmd = rx.recv() => match cmd {
                    Some(Cmd::Data(bytes)) => {
                        if channel.data(&bytes[..]).await.is_err() { break; }
                    }
                    Some(Cmd::Resize(cols, rows)) => {
                        let _ = channel.window_change(cols, rows, 0, 0).await;
                    }
                    Some(Cmd::Close) | None => break,
                },
                () = sleep_until(deadline), if flush_at.is_some() => {}
            }

            // 攒满一批，或者计时器到点：发出去
            if !pending.is_empty()
                && (pending.len() >= PTY_BATCH_BYTES
                    || flush_at.is_some_and(|t| Instant::now() >= t))
            {
                sink.pty_data(&id, &pending);
                pending.clear();
                flush_at = None;
            }
        }

        // 退出前把最后半批送走
        if !pending.is_empty() {
            sink.pty_data(&id, &pending);
        }
        let _ = channel.close().await;
        sink.pty_exit(PtyExit { id });
    });
}

/// 在**已有**连接上再开一条通道，申请 PTY 后直接执行命令，不启 shell。
///
/// 给「进容器」用：容器会话与宿主机会话共用同一条 SSH 连接，因此不重新握手、
/// 不重新认证、不用再输一遍密码或口令。新会话有自己的 PTY 事件循环与输入通道，
/// 宿主机那条完全不受影响；关掉容器标签只是关这一条通道。
///
/// 这条会话**不挂 SFTP**：容器里没有 sftp subsystem，指向宿主机目录只会误导人。
///
/// # Errors
///
/// 宿主机会话不存在、通道打不开、PTY 申请被拒，或命令启动失败。
pub(crate) async fn open_exec_session(
    sink: Arc<dyn EventSink>,
    state: &SshState,
    host_id: &str,
    command: &str,
    cols: u32,
    rows: u32,
) -> AppResult<String> {
    let handle = state.handle(host_id)?;

    let channel = {
        let h = handle.read().await;
        h.channel_open_session()
            .await
            .map_err(|e| AppError::other(format!("打开会话通道失败：{e}")))?
    };

    channel
        .request_pty(
            true,
            TERM_TYPE,
            cols.clamp(*PTY_COLS_RANGE.start(), *PTY_COLS_RANGE.end()),
            rows.clamp(*PTY_ROWS_RANGE.start(), *PTY_ROWS_RANGE.end()),
            0,
            0,
            &[],
        )
        .await
        .map_err(|e| AppError::other(format!("申请 PTY 失败：{e}")))?;

    channel
        .exec(true, command)
        .await
        .map_err(|e| AppError::other(format!("启动命令失败：{e}")))?;

    let id = uuid::Uuid::new_v4().to_string();
    let (tx, rx) = mpsc::channel::<Cmd>(64);

    spawn_session_pump(channel, rx, sink, id.clone());

    state
        .sessions
        .lock()
        .map_err(|_| AppError::other("会话表锁定失败"))?
        .insert(id.clone(), SessionEntry { tx, handle });

    Ok(id)
}

/// 建立连接并启动 PTY 事件循环。
///
/// 只做业务：参数解包、错误映射、事件转发都在 `commands::ssh` 里完成。
pub(crate) async fn connect(
    sink: Arc<dyn EventSink>,
    state: &SshState,
    logs: &SessionLogState,
    opts: ConnectOpts,
) -> AppResult<ConnectResult> {
    if opts.host.trim().is_empty() {
        return Err(AppError::other("主机地址不能为空"));
    }

    let outcome: Arc<Mutex<Option<KeyOutcome>>> = Arc::new(Mutex::new(None));
    // `-R` 的端口映射：本次连接独享，网络层建好之前就要交给 handler
    let remotes: RemoteTargets = Arc::new(Mutex::new(HashMap::new()));
    let mut handle = open_any(state, &opts, &sink, &outcome, &remotes).await?;

    let fingerprint = outcome
        .lock()
        .ok()
        .and_then(|g| g.clone())
        .map(|o| o.fingerprint)
        .unwrap_or_default();

    authenticate(&mut handle, &opts, state, &sink).await?;

    // 转发通道要在同一条连接上开，句柄交给会话表托管到断开为止
    let handle = Arc::new(RwLock::new(handle));

    let channel = {
        let h = handle.read().await;
        h.channel_open_session()
            .await
            .map_err(|e| AppError::other(format!("打开会话通道失败：{e}")))?
    };

    channel
        .request_pty(
            true,
            TERM_TYPE,
            opts.cols
                .clamp(*PTY_COLS_RANGE.start(), *PTY_COLS_RANGE.end()),
            opts.rows
                .clamp(*PTY_ROWS_RANGE.start(), *PTY_ROWS_RANGE.end()),
            0,
            0,
            &[],
        )
        .await
        .map_err(|e| AppError::other(format!("申请 PTY 失败：{e}")))?;

    channel
        .request_shell(true)
        .await
        .map_err(|e| AppError::other(format!("启动 shell 失败：{e}")))?;

    // 申请 agent 转发：服务端之后开的 `auth-agent@openssh.com` 通道由 handler
    // 桥接到本机 agent。服务端不支持时只是没有转发，不影响登录。
    request_agent_forward(&channel, opts.forward_agent).await;

    let id = uuid::Uuid::new_v4().to_string();
    let (tx, rx) = mpsc::channel::<Cmd>(64);

    // 同一条连接上再开一个 sftp subsystem 通道；失败不阻断终端使用
    let slot = {
        let h = handle.read().await;
        match sftp::open(&h).await {
            Ok((session, cwd)) => sftp::Slot::Ready {
                session: Arc::new(session),
                cwd,
            },
            Err(e) => sftp::Slot::Failed {
                message: e.to_string(),
            },
        }
    };
    state.set_slot(&id, slot);

    // 日志在启动读循环之前开好：提示符、登录 banner 就是最早的几个数据包，
    // 等前端拿到会话 id 再回来开就漏了开头。开不出来只影响记录，不影响连接。
    let log_path = opts
        .log_name
        .as_deref()
        .and_then(|name| sessionlog::start(logs, &id, name).ok());

    spawn_session_pump(channel, rx, sink, id.clone());

    state
        .sessions
        .lock()
        .map_err(|_| AppError::other("会话表锁定失败"))?
        .insert(id.clone(), SessionEntry { tx, handle });
    state.set_remotes(&id, remotes);

    Ok(ConnectResult {
        session_id: id,
        banner: format!("{}@{}:{}", opts.user, opts.host, opts.port),
        fingerprint,
        log_path,
    })
}

/// 把前端输入写进 PTY。
pub(crate) async fn write_input(state: &SshState, id: &str, data: String) -> AppResult<()> {
    match state.sender(id) {
        Some(tx) => tx
            .send(Cmd::Data(data.into_bytes()))
            .await
            .map_err(|_| AppError::not_connected("会话已关闭")),
        None => Err("会话不存在".into()),
    }
}

/// 终端尺寸变化，转发给服务端 PTY。
pub(crate) async fn resize(state: &SshState, id: &str, cols: u32, rows: u32) -> AppResult<()> {
    if let Some(tx) = state.sender(id) {
        let _ = tx.send(Cmd::Resize(cols.max(1), rows.max(1))).await;
    }
    Ok(())
}

/// 主动断开：移出会话表、丢弃 SFTP 通道、通知事件循环退出。
pub(crate) async fn disconnect(state: &SshState, id: &str) -> AppResult<()> {
    let entry = state
        .sessions
        .lock()
        .map_err(|_| "会话表锁定失败".to_string())?
        .remove(id);

    state.drop_sftp(id);
    // 会话没了，它开的转发也不该继续监听
    state.drop_forwards(id);
    state.drop_remotes(id);
    // 采样样本一并丢掉，重连后从零开始算
    state.drop_prev_sample(id);

    if let Some(entry) = entry {
        let _ = entry.tx.send(Cmd::Close).await;
    }
    Ok(())
}

pub(crate) fn known_hosts_path_of(state: &SshState) -> String {
    state.known_path().display().to_string()
}

pub(crate) fn forget_host(state: &SshState, host: &str, port: u16) -> AppResult<()> {
    let hostkey = known_hosts::host_key(host, port);
    known_hosts::remove(state.known_path(), &hostkey)
        .map_err(|e| AppError::other(format!("写入 known_hosts 失败：{e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chain_parses_camel_case_and_defaults_port() {
        let json = r#"{"kind":"chain","hops":[
            {"host":"bastion-1","port":22,"user":"ops","keyPath":"/k/id"},
            {"host":"bastion-2","user":"root"}
        ]}"#;
        let spec: ProxySpec = serde_json::from_str(json).expect("chain 应能解析");
        let ProxySpec::Chain { hops } = spec else {
            panic!("应解析成 Chain");
        };
        assert_eq!(hops.len(), 2);
        assert_eq!(hops[0].user, "ops");
        assert_eq!(hops[0].key_path.as_deref(), Some("/k/id"));
        assert_eq!(hops[1].port, 22, "缺省端口补 22");
    }

    #[test]
    fn old_jump_variant_still_parses() {
        let json = r#"{"kind":"jump","host":"bastion","port":2222,"user":"ops","password":"p"}"#;
        let spec: ProxySpec = serde_json::from_str(json).expect("老配置仍要能读");
        assert!(matches!(spec, ProxySpec::Jump { port: 2222, .. }));
    }

    #[test]
    fn hop_opts_keeps_agent_switch_from_target() {
        let hop = HopSpec {
            host: "bastion".into(),
            port: 22,
            user: "ops".into(),
            password: String::new(),
            key_path: None,
            key_passphrase: None,
            save_password: false,
            auth_type: None,
        };
        let target = ConnectOpts {
            host: "10.0.0.9".into(),
            port: 22,
            user: "root".into(),
            password: String::new(),
            key_path: None,
            key_passphrase: None,
            use_agent: true,
            forward_agent: true,
            accept_fingerprint: Some("SHA256:abc".into()),
            cols: 120,
            rows: 32,
            proxy: None,
            client_id: "tab-1".into(),
            log_name: None,
        };
        let o = hop_opts(&hop, &target).expect("继承模式应合法");
        assert!(o.use_agent);
        // 转发只给最终会话，跳板机不该拿到本机 agent
        assert!(!o.forward_agent);
        assert_eq!(o.accept_fingerprint.as_deref(), Some("SHA256:abc"));
        assert_eq!(o.host, "bastion");
        // 提问要弹回发起连接的那个标签，不能因为经过跳板就找不着人
        assert_eq!(o.client_id, "tab-1");
    }

    #[test]
    fn auth_reply_round_trip() {
        let state = SshState::default();
        let (id, rx) = state.park_auth().expect("登记提问");
        state
            .answer_auth(&id, Some(vec!["123456".into()]))
            .expect("送出回答");
        let got = rx.blocking_recv().expect("等待端仍然有效");
        assert_eq!(got, Some(vec!["123456".to_string()]));
        // 票据只用一次：重复提交要报错，而不是悄悄吞掉
        assert!(state.answer_auth(&id, None).is_err());
    }

    #[test]
    fn hop_opts_honors_per_hop_auth_mode() {
        let mut hop = HopSpec {
            host: "bastion".into(),
            port: 22,
            user: "ops".into(),
            password: "hop-pass".into(),
            key_path: Some("/k/id".into()),
            key_passphrase: Some("pp".into()),
            save_password: true,
            auth_type: Some("agent".into()),
        };
        let mut target = ConnectOpts {
            host: "10.0.0.9".into(),
            port: 22,
            user: "root".into(),
            password: "t-pass".into(),
            key_path: Some("/target/key".into()),
            key_passphrase: Some("tp".into()),
            use_agent: false,
            forward_agent: true,
            accept_fingerprint: None,
            cols: 0,
            rows: 0,
            proxy: None,
            client_id: "tab-1".into(),
            log_name: None,
        };
        let agent = hop_opts(&hop, &target).expect("agent 模式");
        assert!(agent.use_agent);
        assert!(agent.key_path.is_none());
        assert!(agent.password.is_empty());

        hop.auth_type = Some("password".into());
        target.use_agent = true;
        let pw = hop_opts(&hop, &target).expect("密码模式");
        assert!(!pw.use_agent);
        assert!(pw.key_path.is_none());
        assert_eq!(pw.password, "hop-pass");

        hop.auth_type = Some("key".into());
        let key = hop_opts(&hop, &target).expect("私钥模式");
        assert!(!key.use_agent);
        assert_eq!(key.key_path.as_deref(), Some("/k/id"));
        assert_eq!(key.key_passphrase.as_deref(), Some("pp"));
        assert!(key.password.is_empty());

        hop.key_path = None;
        assert!(hop_opts(&hop, &target).is_err(), "选了私钥却没填路径应报错");
    }

    #[test]
    fn sudo_stdin_puts_password_first_then_script() {
        let (cmd, input) = sudo_stdin("echo '@bin'; id", "hunter2");
        // 提示串置空，否则非 tty 下会往 stdout 打 `[sudo] password for ...`
        assert_eq!(cmd, "sudo -S -p '' sh -s");
        assert_eq!(
            String::from_utf8_lossy(&input),
            "hunter2\necho '@bin'; id\n"
        );
    }

    #[test]
    fn sudo_stdin_cuts_password_at_newline() {
        // 口令里混进换行时，多出来的行会被 sh 当成脚本第一句执行
        let (_, input) = sudo_stdin("id\n", "p\nrm -rf /");
        assert_eq!(String::from_utf8_lossy(&input), "p\nid\n");
    }

    #[test]
    fn auth_reply_cancel_is_forwarded() {
        let state = SshState::default();
        let (id, rx) = state.park_auth().expect("登记提问");
        state.answer_auth(&id, None).expect("送出取消");
        assert_eq!(rx.blocking_recv().ok(), Some(None));
    }
}
