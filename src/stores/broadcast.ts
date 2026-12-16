/**
 * 命令广播：把当前终端的输入再发给勾选的目标会话。
 *
 * 只在用户显式打开开关时生效 —— 广播状态下敲一条 `rm` 会同时命中多台机器，
 * 所以开关刻意不持久化：重启一定是关着的；但上次勾选的目标会记住，
 * 下次开启时若这些标签还在连接就直接沿用，避免每次重新选。
 */

import { ptyInput } from "../api/ssh";
import { writeBroadcastTargets } from "./persist";
import { store } from "./state";

export interface BroadcastCandidate {
  /** 标签 / 分屏的稳定键（store.conns 的 key） */
  key: string;
  /** 后端当前连接 id，断线重连会变 */
  sessionId: string;
  /** 列表展示名，分屏会带「· 分屏」后缀 */
  name: string;
  /** 会话分组，便于按生产 / 测试辨认目标 */
  group: string;
}

function baseKey(key: string): string {
  return key.split("#")[0] ?? key;
}

function candidateOf(key: string, sessionId: string): BroadcastCandidate {
  const base = baseKey(key);
  const tab = store.tabs.find((t) => t.id === base);
  const meta =
    store.sessions.find((s) => s.id === base) ??
    store.adhocSessions.find((s) => s.id === base) ??
    store.localSessions.find((s) => s.id === base);
  const suffix = key.endsWith("#split") ? " · 分屏" : "";
  return {
    key,
    sessionId,
    name: `${tab?.name || meta?.name || base}${suffix}`,
    group: meta?.group ?? "",
  };
}

/** 除当前终端外、当前已连接且可作为广播目标的会话 */
export function broadcastCandidates(excludeSessionId = ""): BroadcastCandidate[] {
  const out: BroadcastCandidate[] = [];
  const seen = new Set<string>();
  for (const [key, c] of Object.entries(store.conns)) {
    if (!c.sessionId || c.sessionId === excludeSessionId || seen.has(c.sessionId)) continue;
    seen.add(c.sessionId);
    out.push(candidateOf(key, c.sessionId));
  }
  return out;
}

/** 当前实际会收到广播的连接：只取用户勾选过的目标 */
export function broadcastTargets(excludeSessionId = ""): string[] {
  const selected = new Set(store.ui.broadcastSelected);
  if (!selected.size) return [];
  return broadcastCandidates(excludeSessionId)
    .filter((c) => selected.has(c.key))
    .map((c) => c.sessionId);
}

export function broadcastInput(fromSessionId: string, data: string) {
  for (const id of broadcastTargets(fromSessionId)) {
    ptyInput(id, data).catch(() => {});
  }
}

/** 覆盖目标集合并持久化；只保留当前存在的标签键，避免垃圾键越积越多 */
export function setBroadcastTargets(keys: string[]) {
  const alive = new Set(Object.keys(store.conns));
  const next = [...new Set(keys)].filter((k) => alive.has(k));
  store.ui.broadcastSelected = next;
  writeBroadcastTargets(next);
}

/** 勾选 / 取消一个广播目标 */
export function toggleBroadcastTarget(key: string) {
  const cur = store.ui.broadcastSelected;
  setBroadcastTargets(cur.includes(key) ? cur.filter((k) => k !== key) : [...cur, key]);
}

/**
 * 找到与当前终端同一标签的另一块分屏（存在且已连接时）。
 * 当前在主标签则找 `#split`，当前在分屏则找主标签。
 */
export function broadcastSiblingKey(currentSessionId: string): string {
  const entry = Object.entries(store.conns).find(([, c]) => c.sessionId === currentSessionId);
  if (!entry) return "";
  const [key] = entry;
  const base = baseKey(key);
  const sibling = key.endsWith("#split") ? base : `${base}#split`;
  return store.conns[sibling]?.sessionId ? sibling : "";
}

/** 只把当前分屏的另一块设为目标；没有分屏时清空选择 */
export function selectBroadcastSibling(currentSessionId: string) {
  const sibling = broadcastSiblingKey(currentSessionId);
  setBroadcastTargets(sibling ? [sibling] : []);
}

/**
 * 切换广播开关。
 * 开启前先整理目标：上次勾选的标签若当前一条在线都没有，则默认全选当前候选，
 * 让用户立刻能广播；之后可在提示条里逐个勾除。
 */
export function toggleBroadcast(currentSessionId: string) {
  if (store.ui.broadcast) {
    store.ui.broadcast = false;
    return;
  }
  const candidates = broadcastCandidates(currentSessionId);
  if (!candidates.length) return;
  const active = candidates.filter((c) => store.ui.broadcastSelected.includes(c.key));
  if (!active.length) setBroadcastTargets(candidates.map((c) => c.key));
  store.ui.broadcast = true;
}

export function setBroadcast(on: boolean) {
  store.ui.broadcast = on;
}
