/**
 * 命令层封装：页面与 store 不再直接写 `invoke("xxx", ...)` 字符串。
 *
 * 好处是命令名只有一处出现，参数名与 Rust 侧签名对齐，改后端时编译期就能发现。
 */

import { invoke } from "@tauri-apps/api/core";

import type { ConnectOptions, ConnectResult, ProbeResult } from "../types";

export const sshConnect = (opts: ConnectOptions) => invoke<ConnectResult>("ssh_connect", { opts });

/** 逐跳连接测试：只做连通与认证，不建终端 / 会话 */
export const sshProbe = (opts: ConnectOptions) => invoke<ProbeResult>("ssh_probe", { opts });

export const ptyInput = (id: string, data: string) => invoke<void>("pty_input", { id, data });

export const ptyResize = (id: string, cols: number, rows: number) =>
  invoke<void>("pty_resize", { id, cols, rows });

export const sshDisconnect = (id: string) => invoke<void>("ssh_disconnect", { id });

/**
 * 回答交互式认证提问（OTP / 2FA）。
 *
 * `responses` 为 `null` 表示用户放弃输入：后端会立刻把这次连接判为认证失败，
 * 而不是让 `ssh_connect` 一直挂着等一个永远不会来的答案。
 */
export const sshAuthReply = (requestId: string, responses: string[] | null) =>
  invoke<void>("ssh_auth_reply", { requestId, responses });

/** known_hosts 文件路径，设置面板展示用。 */
export const knownHostsPath = () => invoke<string>("known_hosts_path");

/** 移除某主机的旧指纹，用于指纹变更后重新信任。 */
export const forgetHost = (host: string, port: number) =>
  invoke<void>("forget_host", { host, port });
