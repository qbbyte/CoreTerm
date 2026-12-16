/**
 * 端口转发：开启、关闭、拉取，以及"存到会话里，下次连接自动开启"。
 *
 * 权威状态在 Rust 侧（监听端口也在那边），这里只做镜像：
 * 每次操作后整体重拉一次，前端不自己猜列表该怎么变。
 */

import { forwardList, forwardStart, forwardStop } from "../api/forward";
import { sessionUpsert } from "../api/session";
import type { ForwardRule } from "../types";
import { pushLog } from "./eventlog";
import { writeForwardBookmarks, type ForwardBookmark } from "./persist";
import { store } from "./state";

/** 拉取当前连接会话的转发列表；没连上就清空。 */
export async function refreshForwards() {
  const id = store.conn.sessionId;
  if (!id) {
    store.forwards = [];
    return;
  }
  try {
    store.forwards = await forwardList(id);
  } catch {
    // 连接刚断掉时拉取会失败，保持空列表比弹错误更合适
    store.forwards = [];
  }
}

/**
 * 开启一条转发。
 *
 * `sessionId` 只在"非活动标签连上后自动恢复规则"时需要显式传入 ——
 * 否则会按 `store.conn.sessionId` 开到当前活动的那条连接上。
 */
export async function startForward(rule: Omit<ForwardRule, "id">, sessionId?: string) {
  const id = sessionId || store.conn.sessionId;
  if (!id) throw new Error("尚未连接，无法开启转发");
  const created = await forwardStart(id, { ...rule, id: "" });
  pushLog("info", "转发", `开启 ${forwardLabel(created)}`);
  // 只有活动连接才刷新面板列表
  if (id === store.conn.sessionId) await refreshForwards();
  return created;
}

export async function stopForward(forwardId: string) {
  const rule = store.forwards.find((f) => f.id === forwardId);
  await forwardStop(forwardId);
  pushLog("info", "转发", `停止 ${rule ? forwardLabel(rule) : forwardId.slice(0, 8)}`);
  await refreshForwards();
}

export function resetForwards() {
  store.forwards = [];
  store.forwardOpen = false;
}

/** 某条会话保存的规则（没选会话时为空）。 */
export function savedForwards(sessionId: string): ForwardRule[] {
  return store.sessions.find((s) => s.id === sessionId)?.forwards ?? [];
}

/**
 * 把规则写回 `sessions.json`。
 *
 * `id` 一律清空：它只是运行期会话里的标识，持久化时留着没意义，
 * 还会让两条不同会话的规则撞上同一个 id。
 */
export async function saveForwards(sessionId: string, rules: ForwardRule[]) {
  const meta = store.sessions.find((s) => s.id === sessionId);
  if (!meta) return;
  const clean = rules.map((r) => ({ ...r, id: "" }));
  store.sessions = await sessionUpsert({ ...meta, forwards: clean });
}

/** 判断两条规则是不是"同一条"：同类型 + 同监听地址端口。 */
export function sameRule(a: ForwardRule, b: ForwardRule) {
  return a.kind === b.kind && a.bindHost === b.bindHost && a.bindPort === b.bindPort;
}

/** 面板上的展示文案：`8080 → db:3306` / `1080 → SOCKS5` / `远端 9000 → 本机 3000` */
export function forwardLabel(rule: ForwardRule) {
  const local = `${rule.bindHost}:${rule.bindPort}`;
  if (rule.kind === "local") return `${local} → ${rule.destHost}:${rule.destPort}`;
  if (rule.kind === "remote") {
    return `远端 ${local} → 本机 ${rule.destHost}:${rule.destPort}`;
  }
  return `${local} → SOCKS5`;
}

/** 类型角标文案 */
export function forwardKindLabel(kind: ForwardRule["kind"]) {
  if (kind === "local") return "本地";
  if (kind === "remote") return "远程";
  return "动态";
}

// ---------------------------------------------------------------- 全局收藏
//
// 与「存到会话」的分工：
//   - 存到会话：跟着某台机器走，只在那条会话连上后自动开
//   - 全局收藏：跨会话，勾了「连上就开」之后任何连接建立都会尝试开一次
//
// 后者解决的是"同一个本地端口，换台机器调试也要用"这种场景 —— 以前每换一台
// 就得重新配一次。

function toBookmark(rule: ForwardRule | Omit<ForwardRule, "id">): ForwardBookmark {
  return {
    kind: rule.kind,
    bindHost: rule.bindHost,
    bindPort: rule.bindPort,
    destHost: rule.destHost,
    destPort: rule.destPort,
    auto: false,
  };
}

function sameBookmark(a: ForwardBookmark, b: ForwardBookmark) {
  return a.kind === b.kind && a.bindHost === b.bindHost && a.bindPort === b.bindPort;
}

/** 这条规则是否已在全局收藏里 */
export function isBookmarked(rule: ForwardRule) {
  const target = toBookmark(rule);
  return store.ui.forwardBookmarks.some((b) => sameBookmark(b, target));
}

export function bookmarkOf(rule: ForwardRule): ForwardBookmark | undefined {
  const target = toBookmark(rule);
  return store.ui.forwardBookmarks.find((b) => sameBookmark(b, target));
}

/** 星标切换：加入时默认不自动开，由用户在收藏列表里自己勾 */
export function toggleBookmark(rule: ForwardRule) {
  const target = toBookmark(rule);
  const exists = store.ui.forwardBookmarks.some((b) => sameBookmark(b, target));
  store.ui.forwardBookmarks = exists
    ? store.ui.forwardBookmarks.filter((b) => !sameBookmark(b, target))
    : [...store.ui.forwardBookmarks, target];
  writeForwardBookmarks(store.ui.forwardBookmarks);
}

/** 勾选 / 取消「连上就开」 */
export function setBookmarkAuto(bookmark: ForwardBookmark, auto: boolean) {
  store.ui.forwardBookmarks = store.ui.forwardBookmarks.map((b) =>
    sameBookmark(b, bookmark) ? { ...b, auto } : b
  );
  writeForwardBookmarks(store.ui.forwardBookmarks);
}

export function removeBookmark(bookmark: ForwardBookmark) {
  store.ui.forwardBookmarks = store.ui.forwardBookmarks.filter((b) => !sameBookmark(b, bookmark));
  writeForwardBookmarks(store.ui.forwardBookmarks);
}

/**
 * 连接建立后按全局收藏自动开一遍。
 *
 * 单条失败只跳过 —— 最常见的原因是本地端口已被另一条会话占着，
 * 这属于正常情况，不该在终端里打断用户，只写一行事件日志。
 */
export async function openBookmarkedForwards(sessionId: string) {
  const auto = store.ui.forwardBookmarks.filter((b) => b.auto);
  if (!auto.length) return;
  let failed = 0;
  for (const b of auto) {
    try {
      await startForward(
        {
          kind: b.kind,
          bindHost: b.bindHost,
          bindPort: b.bindPort,
          destHost: b.destHost,
          destPort: b.destPort,
        },
        sessionId
      );
    } catch {
      failed += 1;
    }
  }
  if (failed) {
    pushLog("warn", "转发", `收藏里有 ${failed} 条规则没能自动开启（本地端口可能已被占用）`);
  }
  if (sessionId === store.conn.sessionId) await refreshForwards();
}
