mod adapters;
mod commands;
mod config;
mod domain;
mod error;
mod events;

use domain::localterm::LocalState;
use domain::logtail::LogTailState;
use domain::sessionlog::SessionLogState;
use domain::ssh::SshState;

/// 启动应用：注册插件、托管连接状态、挂上全部命令。
///
/// # Panics
///
/// 上下文初始化失败（`tauri.conf.json` 或图标资源缺失）或事件循环异常退出时 panic，
/// 属于不可恢复错误。
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(adapters::desktop::DesktopState::default())
        .manage(SshState::default())
        .manage(LocalState::default())
        .manage(LogTailState::default())
        .manage(SessionLogState::default())
        .setup(|app| {
            adapters::desktop::setup_tray(app)?;
            Ok(())
        })
        .on_window_event(adapters::desktop::on_window_event)
        .invoke_handler(tauri::generate_handler![
            commands::desktop::desktop_sync_prefs,
            commands::desktop::notify_transfer,
            commands::ssh::ssh_connect,
            commands::ssh::pty_input,
            commands::ssh::pty_resize,
            commands::ssh::ssh_disconnect,
            commands::ssh::ssh_auth_reply,
            commands::ssh::ssh_probe,
            commands::localterm::local_shells,
            commands::localterm::local_open,
            commands::batch::batch_exec,
            commands::forward::forward_start,
            commands::forward::forward_stop,
            commands::forward::forward_list,
            commands::sysmon::sysmon_snapshot,
            commands::osprobe::os_probe,
            commands::logtail::log_tail_start,
            commands::logtail::log_tail_stop,
            commands::ports::port_list,
            commands::firewall::firewall_status,
            commands::checkup::checkup_scan,
            commands::docker::docker_list,
            commands::docker::docker_logs,
            commands::docker::docker_exec_open,
            commands::host::known_hosts_path,
            commands::host::forget_host,
            commands::key::ssh_key_list,
            commands::key::ssh_key_generate,
            commands::key::ssh_key_inspect,
            commands::key::ssh_key_delete,
            commands::key::ssh_key_rename,
            commands::key::ssh_key_deploy,
            commands::key::key_pass_save,
            commands::key::key_pass_get,
            commands::key::key_pass_delete,
            commands::sftp::sftp_status,
            commands::sftp::sftp_list,
            commands::sftp::sftp_mkdir,
            commands::sftp::sftp_rename,
            commands::sftp::sftp_remove,
            commands::sftp::sftp_attrs,
            commands::sftp::sftp_set_attrs,
            commands::sftp::sftp_read_text,
            commands::sftp::sftp_check_conflict,
            commands::sftp::sftp_fetch_for_edit,
            commands::sftp::sftp_push_from_edit,
            commands::sftp::sftp_upload,
            commands::sftp::sftp_download,
            commands::sftp::transfer_cancel,
            commands::sftp::transfer_pause,
            commands::sftp::transfer_set_limit,
            commands::sftp::transfer_set_task_limit,
            commands::session::sessions_list,
            commands::session::session_upsert,
            commands::session::session_delete,
            commands::session::sessions_path,
            commands::session::ssh_config_scan,
            commands::sessionlog::session_log_stop,
            commands::sessionlog::session_logs_dir,
            commands::sessionlog::session_logs_stats,
            commands::sessionlog::session_logs_prune,
            commands::sessionlog::session_logs_clear,
            commands::sessionlog::session_logs_open,
            commands::credential::cred_save,
            commands::credential::cred_get,
            commands::credential::cred_delete,
            commands::local_fs::local_stat,
            commands::local_fs::local_list_dir,
            commands::local_fs::local_write_text,
            commands::local_fs::local_read_text,
        ])
        .run(tauri::generate_context!())
        .expect("error while running CoreTerm");
}
