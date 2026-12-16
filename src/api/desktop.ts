/**
 * 桌面壳能力（系统托盘 / 通知）。
 *
 * 非 Tauri 环境（vite preview）没有对应命令，调用方统一 catch 忽略。
 */

import { invoke } from "@tauri-apps/api/core";

/** 把关闭到托盘与传输通知开关同步给 Rust 侧 */
export function syncDesktopPrefs(closeToTray: boolean, notifyTransfers: boolean): Promise<void> {
  return invoke("desktop_sync_prefs", { closeToTray, notifyTransfers });
}

/** 弹一条系统通知；权限被拒或系统不支持时静默失败 */
export function notifyTransfer(title: string, body: string): Promise<void> {
  return invoke("notify_transfer", { title, body });
}
