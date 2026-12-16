/** 会话配置（sessions.json）的读写命令。 */

import { invoke } from "@tauri-apps/api/core";

import type { SessionMeta, SshConfigScan } from "../types";

export const sessionList = () => invoke<SessionMeta[]>("sessions_list");

export const sessionUpsert = (meta: SessionMeta) =>
  invoke<SessionMeta[]>("session_upsert", { meta });

export const sessionDelete = (id: string) => invoke<SessionMeta[]>("session_delete", { id });

/** sessions.json 的绝对路径，设置面板展示用。 */
export const sessionsPath = () => invoke<string>("sessions_path");

/** 扫描 ~/.ssh/config，只读不写；写入交给 sessionUpsert 逐条完成。 */
export const sshConfigScan = () => invoke<SshConfigScan>("ssh_config_scan");
