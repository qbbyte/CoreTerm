/**
 * 终端会话日志：把输出原样落盘到 `<app_dir>/logs`。
 *
 * 开始记录没有独立命令 —— 文件由 `ssh_connect` / `local_open` 在建立 PTY 时
 * 一并开好，登录 banner 与首个提示符才不会漏；这里只有收尾与查目录。
 */

import { invoke } from "@tauri-apps/api/core";

/** 结束记录。会话自己退出时后端也会在 `pty:exit` 上兜底收尾。 */
export const sessionLogStop = (id: string) => invoke<void>("session_log_stop", { id });

/** 日志目录，设置面板展示 / 复制用。 */
export const sessionLogsDir = () => invoke<string>("session_logs_dir");
