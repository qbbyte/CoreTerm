//! `EventSink` 的 Tauri 实现：把领域事件转发成窗口事件。

use std::sync::Arc;

use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use tauri::{AppHandle, Emitter, Manager};

use crate::domain::sessionlog::{self, SessionLogState};
use crate::events::{
    self, AuthPrompt, EventSink, LogData, LogExit, Notice, PtyData, PtyExit, TransferProgress,
};

/// 包一层 `AppHandle`，让领域层不必认识 Tauri。
pub struct TauriSink {
    app: AppHandle,
}

impl TauriSink {
    pub fn new(app: AppHandle) -> Self {
        Self { app }
    }
}

/// 命令层统一用这个把 `AppHandle` 变成端口对象。
pub fn sink_of(app: &AppHandle) -> Arc<dyn EventSink> {
    Arc::new(TauriSink::new(app.clone()))
}

impl EventSink for TauriSink {
    fn pty_data(&self, id: &str, bytes: &[u8]) {
        // 会话日志接在这条输出通道上：SSH 与本地终端都走 `pty:data`，
        // 在这里落一次盘两边都覆盖，不必改两个读循环。
        // 没开记录的会话在表里查不到，代价就是一次哈希查找。
        if let Some(state) = self.app.try_state::<SessionLogState>() {
            sessionlog::append(&state, id, bytes);
        }
        let _ = self.app.emit(
            events::PTY_DATA,
            PtyData {
                id: id.to_string(),
                data: B64.encode(bytes),
            },
        );
    }

    fn pty_exit(&self, payload: PtyExit) {
        // 会话一结束就封口：无论是远端踢人、主动断开还是本地 shell 敲了 exit，
        // 收尾都在这一条事件上，前端漏掉调用也不会把文件句柄一直挂着。
        if let Some(state) = self.app.try_state::<SessionLogState>() {
            sessionlog::stop(&state, &payload.id);
        }
        let _ = self.app.emit(events::PTY_EXIT, payload);
    }

    fn transfer(&self, payload: TransferProgress) {
        let _ = self.app.emit(events::SFTP_PROGRESS, payload);
    }

    fn log_data(&self, payload: LogData) {
        let _ = self.app.emit(events::LOG_DATA, payload);
    }

    fn log_exit(&self, payload: LogExit) {
        let _ = self.app.emit(events::LOG_EXIT, payload);
    }

    fn auth_prompt(&self, payload: AuthPrompt) {
        let _ = self.app.emit(events::AUTH_PROMPT, payload);
    }

    fn notice(&self, payload: Notice) {
        let _ = self.app.emit(events::NOTICE, payload);
    }
}
