//! 防火墙命令：读一次远端防火墙状态与规则。只读，不提供改规则的操作。

use tauri::State;

use crate::domain::firewall::{self, FirewallStatus};
use crate::domain::ssh::SshState;
use crate::error::AppResult;

/// 探一次。四个后端一个 `exec` 采完，装了哪个、生效的是哪个都在返回体里。
///
/// `sudo_password` 是可选的：带了就以 root 跑同一段只读脚本（ufw 与裸 nftables /
/// iptables 才读得到规则）。口令只经内存传一次，不写盘、不进凭据库。
#[tauri::command]
pub async fn firewall_status(
    state: State<'_, SshState>,
    id: String,
    sudo_password: Option<String>,
) -> AppResult<FirewallStatus> {
    firewall::status(state.inner(), &id, sudo_password.as_deref()).await
}
