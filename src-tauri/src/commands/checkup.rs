//! 体检命令：一条 `exec` 采四项，逐项给结论。只读。

use tauri::State;

use crate::domain::checkup::{self, Checkup};
use crate::domain::ssh::SshState;
use crate::error::AppResult;

/// 扫一次。失败的服务、等待重启、最满的分区、时间同步四项都在返回体里。
#[tauri::command]
pub async fn checkup_scan(state: State<'_, SshState>, id: String) -> AppResult<Checkup> {
    checkup::scan(state.inner(), &id).await
}
