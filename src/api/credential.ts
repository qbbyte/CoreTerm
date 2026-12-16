/** 系统凭据库（Windows 凭据管理器 / Keychain / Secret Service）相关命令。 */

import { invoke } from "@tauri-apps/api/core";

import type { CredentialResult } from "../types";

export const credentialGet = (host: string, port: number, user: string) =>
  invoke<CredentialResult>("cred_get", { host, port, user });

export const credentialSave = (host: string, port: number, user: string, password: string) =>
  invoke<void>("cred_save", { host, port, user, password });

export const credentialDelete = (host: string, port: number, user: string) =>
  invoke<void>("cred_delete", { host, port, user });
