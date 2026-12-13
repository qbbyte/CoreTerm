/** SSH 密钥管理命令：生成、查看公钥、部署到远端。 */

import { invoke } from "@tauri-apps/api/core";

import type { SshKeyInfo } from "../types";

/** 列出应用密钥目录下的私钥。 */
export const sshKeyList = () => invoke<SshKeyInfo[]>("ssh_key_list");

/** 生成一把 ed25519 密钥；`name` 为空时后端用 `id_ed25519`。 */
export const sshKeyGenerate = (name: string) =>
  invoke<SshKeyInfo>("ssh_key_generate", { name });

/** 读取任意私钥 / 公钥文件的公钥与指纹。 */
export const sshKeyInspect = (path: string) =>
  invoke<SshKeyInfo>("ssh_key_inspect", { path });

/** 把公钥写进某条已连接会话的远端 `authorized_keys`。 */
export const sshKeyDeploy = (sessionId: string, keyPath: string) =>
  invoke<string>("ssh_key_deploy", { sessionId, keyPath });
