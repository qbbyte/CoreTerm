/** SSH 密钥管理命令：生成、查看公钥、部署到远端。 */

import { invoke } from "@tauri-apps/api/core";

import type { CredentialResult, SshKeyInfo } from "../types";

/** 列出应用密钥目录下的私钥。 */
export const sshKeyList = () => invoke<SshKeyInfo[]>("ssh_key_list");

/** 生成一把 ed25519 密钥；`name` 为空时后端用 `id_ed25519`。 */
export const sshKeyGenerate = (name: string) =>
  invoke<SshKeyInfo>("ssh_key_generate", { name });

/** 读取任意私钥 / 公钥文件的公钥与指纹。 */
export const sshKeyInspect = (path: string) =>
  invoke<SshKeyInfo>("ssh_key_inspect", { path });

/** 删除应用密钥目录里的一把密钥，返回剩余列表。 */
export const sshKeyDelete = (name: string) =>
  invoke<SshKeyInfo[]>("ssh_key_delete", { name });

/** 重命名应用密钥目录里的一把密钥，返回剩余列表。 */
export const sshKeyRename = (from: string, to: string) =>
  invoke<SshKeyInfo[]>("ssh_key_rename", { from, to });

/** 把公钥写进某条已连接会话的远端 `authorized_keys`。 */
export const sshKeyDeploy = (sessionId: string, keyPath: string) =>
  invoke<string>("ssh_key_deploy", { sessionId, keyPath });

/**
 * 私钥口令：按私钥文件路径存进系统凭据库。
 *
 * 不做路径规范化 —— 保存和读取必须用同一个字符串，否则会「记住了却取不到」。
 */
export const keyPassGet = (keyPath: string) =>
  invoke<CredentialResult>("key_pass_get", { keyPath });

export const keyPassSave = (keyPath: string, passphrase: string) =>
  invoke<void>("key_pass_save", { keyPath, passphrase });

export const keyPassDelete = (keyPath: string) =>
  invoke<void>("key_pass_delete", { keyPath });
