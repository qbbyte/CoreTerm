/**
 * 本地终端命令。
 *
 * 起停与 SSH 共用 `pty:data` / `pty:exit`，所以这里只需要「列 shell」和「开一个」
 * 两条命令；输入、尺寸、关闭都复用 `api/ssh.ts` 里那三条（后端按会话 id 路由）。
 */

import { invoke } from "@tauri-apps/api/core";

import type { LocalShellOption } from "../types";

/** 本机可用的 shell：Windows 含 PowerShell / cmd / 各 WSL 发行版 */
export const localShells = () => invoke<LocalShellOption[]>("local_shells");

export interface LocalOpenOptions {
  /** 空串 = 平台默认 shell */
  shell: string;
  cols?: number;
  rows?: number;
  /** 要记会话日志时传文件名主干；不传就不记录 */
  logName?: string | null;
}

/** 起一个本地终端；返回的 sessionId 与 SSH 会话 id 在后续命令里等价 */
export const localOpen = (opts: LocalOpenOptions) =>
  invoke<{ sessionId: string; shell: string; logPath?: string | null }>("local_open", { opts });
