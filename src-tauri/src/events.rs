//! 前端事件契约：事件名与 payload 结构集中在此。
//!
//! 事件名此前是散在各处的字符串字面量，前端也要靠记忆拼写；改一次名字要两边翻。
//! 这里统一用常量，payload 结构只在这里定义一次。
//!
//! 领域层不直接持有 Tauri 的 `AppHandle`，而是依赖这里的 `EventSink` 端口；
//! 具体实现见 `crate::adapters::TauriSink`，测试里可以换成记录用的假实现。

use serde::Serialize;

/// 终端输出。`data` 为 base64，避免 UTF-8 多字节字符跨包截断。
pub const PTY_DATA: &str = "pty:data";

/// 终端会话结束（shell 退出、网络断开、用户主动关闭）。
pub const PTY_EXIT: &str = "pty:exit";

/// SFTP 传输进度与状态变化。
pub const SFTP_PROGRESS: &str = "sftp:progress";

/// 服务器日志增量（tail -F / journalctl -f 推上来的那一块）。
pub const LOG_DATA: &str = "log:data";

/// 服务器日志跟读结束（远端 EOF、通道断开或用户停止）。
pub const LOG_EXIT: &str = "log:exit";

/// 交互式认证（keyboard-interactive）提问：服务端要 OTP / 二次口令时发给前端。
pub const AUTH_PROMPT: &str = "auth:prompt";

/// 应用级提示：后端遇到不影响连接、但用户该知道的异常时推给事件日志。
///
/// 目前用于 `ForwardAgent` 桥接失败 —— 连接照常可用，只是远端拿不到本机 agent，
/// 之前这种情况是静默的，用户只会在远端敲 `ssh` 时莫名被拒。
pub const NOTICE: &str = "app:notice";

#[derive(Clone, Serialize)]
pub struct PtyData {
    pub id: String,
    pub data: String,
}

#[derive(Clone, Serialize)]
pub struct PtyExit {
    pub id: String,
}

/// 目录传输中单个失败的文件，前端可据此展示清单并单独重试。
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FailedFile {
    /// 相对路径（目录内）或文件名，用于界面展示
    pub name: String,
    pub error: String,
    /// 原始来源路径：上传为本地文件，下载为远端文件
    pub source: String,
    /// 重试该文件时要传到的目标目录
    pub target_dir: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferProgress {
    pub tid: String,
    pub name: String,
    /// `upload` 或 `download`
    pub dir: String,
    /// 目标是远端路径还是本地路径
    pub target: String,
    pub size: u64,
    pub transferred: u64,
    /// 本任务的文件数：单文件为 1，整目录为递归后的总数
    pub files: u32,
    /// 已传完的文件数；进度条仍按字节走，这个只用来显示「3/12」
    pub done_files: u32,
    pub status: String,
    /// 失败时的原因；成功为 null
    pub error: Option<String>,
    /// 目录任务中失败的文件明细；单文件任务或全部成功时为空
    pub failed_files: Vec<FailedFile>,
}

/// 领域层向外发事件的端口。
///
/// 用 `Arc<dyn EventSink>` 传给领域函数，返回前就完成克隆，不关心宿主是
/// Tauri 窗口、测试里的收集器还是将来的 CLI。
pub trait EventSink: Send + Sync + 'static {
    /// 终端输出原始字节。`bytes` 是未编码的原始流：实现方负责 base64 后发给
    /// 前端（`PtyData`），会话日志这类本地旁路直接写原始字节，不再多走一遍
    /// base64 编解码。一次调用可能已合并了多包数据（见 `config::PTY_BATCH_*`）。
    fn pty_data(&self, id: &str, bytes: &[u8]);
    fn pty_exit(&self, payload: PtyExit);
    fn transfer(&self, payload: TransferProgress);
    fn log_data(&self, payload: LogData);
    fn log_exit(&self, payload: LogExit);
    /// 认证阶段需要用户输入（验证码、二次口令）时调用，前端弹窗收答案。
    fn auth_prompt(&self, payload: AuthPrompt);
    /// 非致命异常：前端直接写进事件日志，不打断任何流程。
    fn notice(&self, payload: Notice);
}

/// 一条应用级提示，字段与前端事件日志的条目一一对应。
#[derive(Clone, Serialize)]
pub struct Notice {
    /// `info` / `warn` / `error`，前端按这个选颜色
    pub level: String,
    /// 事件日志里的分类名，如 `ForwardAgent`
    pub scope: String,
    /// 直接给用户看的说明，别写成英文错误码
    pub text: String,
}

/// 一次交互式认证提问。
///
/// `requestId` 是回答时的票据：认证可能同时发生在几条连接上（多标签、
/// 批量执行），靠它把答案送回正确的那一条。
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthPrompt {
    pub request_id: String,
    /// 发起连接的标签 id；批量执行等无标签场景为空串
    pub client_id: String,
    pub host: String,
    pub port: u16,
    pub user: String,
    /// 服务端给的提示名，通常是 "password" / "Verification code"
    pub name: String,
    /// 服务端的说明文字，可能为空
    pub instructions: String,
    pub prompts: Vec<AuthPromptItem>,
}

/// 一条问题。`echo` 为假时前端按密码框渲染（验证码一般也不该明文回显）。
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthPromptItem {
    pub text: String,
    pub echo: bool,
}

/// 一段日志文本。远端一次可能推半行，前端按行拼。
#[derive(Clone, Serialize)]
pub struct LogData {
    pub id: String,
    pub target: String,
    pub text: String,
}

/// 日志跟读结束。`reason` 直接给用户看，别写成英文错误码。
#[derive(Clone, Serialize)]
pub struct LogExit {
    pub id: String,
    pub target: String,
    pub reason: String,
}
