/**
 * 快速连接：从一条 `user@host[:port]` 直接开标签。
 *
 * 三条路径：
 * - 主机库里已有同一台机器（user + host + port 全对）→ 直接打开已有会话；
 * - 凭据库里有这台机器的密码 → 开临时会话并自动连；
 * - 都没有 → 开临时会话，把标签停在密码框，输入后回车即连。
 *
 * 临时会话不写 `sessions.json`：快速连接只代表"连一次"，要收进主机库可在终端工具栏
 * 点「保存为会话」，再走完整表单补名字、分组与认证方式。
 */

import { loadCredential } from "./credential";
import { openAdhocSession, openSession } from "./session";
import { store } from "./state";
import { requestAutoConnect } from "./workspace";
import { parseQuickTarget } from "../utils/quickconnect";

export interface QuickResult {
  ok: boolean;
  error?: string;
}

export async function quickConnect(raw: string): Promise<QuickResult> {
  const parsed = parseQuickTarget(raw);
  if (!parsed.ok) return { ok: false, error: parsed.error };
  const { user, host, port } = parsed.target;

  const existing = store.sessions.find(
    (s) => s.host === host && (s.port || 22) === port && (s.user || "root") === user
  );
  if (existing) {
    // 已经开着的标签只切过去，不再发自动连接许可：许可留在队列里，
    // 下次重挂载会把用户主动断开过的会话又悄悄连回来
    const opened = store.tabs.some((t) => t.id === existing.id);
    const auth = existing.authType ?? "password";
    // 这一条能不能自己认证，决定回车之后是真的连上，还是停在连接栏
    const ready =
      auth === "agent" ||
      (auth === "key" && !!existing.keyPath) ||
      (auth === "password" && !opened && !!(await loadCredential(existing)));
    openSession(existing);
    if (!opened && ready) requestAutoConnect(existing.id);
    else if (!opened && auth === "password") store.ui.quickFocus = existing.id;
    return { ok: true };
  }

  // 先取凭据再开标签：自动连接的许可要在终端挂载之前挂上去，
  // 挂晚了组件已经取过一次、不会再等这条异步结果。
  const saved = await loadCredential({ host, port, user }).catch(() => null);
  const meta = openAdhocSession({ user, host, port });
  if (saved) requestAutoConnect(meta.id);
  else store.ui.quickFocus = meta.id;
  return { ok: true };
}
