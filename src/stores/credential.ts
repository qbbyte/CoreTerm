/**
 * 系统凭据库里的密码：读、写、删、整体清空。
 *
 * 密码本身由 Rust 侧交给 keyring，前端只传 host / port / user 三元组。
 */

import { credentialDelete, credentialGet, credentialSave } from "../api/credential";
import { keyPassDelete, keyPassGet, keyPassSave } from "../api/key";
import { sessionUpsert } from "../api/session";
import type { SessionMeta } from "../types";
import { store } from "./state";

/** 凭据的键只有三元组，跳板机也复用同一套 */
type CredKey = Pick<SessionMeta, "host" | "port" | "user">;

/** 从系统凭据库取密码，没有就返回空串 */
export async function loadCredential(meta: CredKey): Promise<string> {
  try {
    const res = await credentialGet(meta.host, meta.port, meta.user);
    return res.found ? res.password : "";
  } catch {
    return "";
  }
}

export async function saveCredential(meta: CredKey, password: string) {
  if (!password) return;
  await credentialSave(meta.host, meta.port, meta.user, password);
}

export async function deleteCredential(meta: CredKey) {
  try {
    await credentialDelete(meta.host, meta.port, meta.user);
  } catch {
    // 本来就没有，忽略
  }
}

/**
 * 私钥口令：与密码共用系统凭据库，但键是私钥文件路径。
 *
 * 同一把密钥可能在多个会话里复用，所以不按 host 存；改口令或换密钥后
 * 旧条目会自然失效（没人再按那个路径取）。
 */
export async function loadKeyPassphrase(keyPath: string): Promise<string> {
  if (!keyPath.trim()) return "";
  try {
    const res = await keyPassGet(keyPath);
    return res.found ? res.password : "";
  } catch {
    return "";
  }
}

export async function saveKeyPassphrase(keyPath: string, passphrase: string) {
  if (!keyPath.trim() || !passphrase) return;
  await keyPassSave(keyPath, passphrase);
}

export async function deleteKeyPassphrase(keyPath: string) {
  if (!keyPath.trim()) return;
  try {
    await keyPassDelete(keyPath);
  } catch {
    // 本来就没有，忽略
  }
}

/** 设置面板用：清掉所有会话对应的凭据，并把「记住密码」开关复位 */
export async function clearAllCredentials() {
  const all = [...store.sessions];
  for (const s of all) {
    await deleteCredential(s);
    // 私钥口令的键是密钥路径：清掉这台会话在用的那把，避免"清了密码口令还在"
    if (s.authType === "key" && s.keyPath) await deleteKeyPassphrase(s.keyPath);
    if (s.savePassword) {
      try {
        store.sessions = await sessionUpsert({ ...s, savePassword: false });
      } catch {
        // 会话已损坏也不阻断清理
      }
    }
  }
}
