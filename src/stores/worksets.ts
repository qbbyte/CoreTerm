/**
 * 工作集：一小组会话，点一下按顺序开成标签。
 *
 * 为什么存在 localStorage 而不是 `sessions.json`：它只是「哪几台一起看」的界面
 * 组织，不是连接配置，跟着别人导出的会话包一起走反而奇怪。代价是不随「会话包」
 * 导出 —— 换机器要重建，这一点在 README 里写明，不假装它是同步的。
 *
 * 成员只存会话 id。会话被删掉之后这里不自动清理（用户可能只是临时删掉再导入），
 * 打开时跳过缺的那几台并把名字报出来 —— 少开两台比静默少开两台强。
 */

import { ref } from "vue";

import { readWorksets, writeWorksets, WORKSET_MAX, type Workset } from "./persist";
import { openSession } from "./session";
import { store } from "./state";
import { underGroup } from "../utils/groups";

export type { Workset } from "./persist";

/** 单例：读一次，之后改完就落盘 */
export const worksets = ref<Workset[]>(readWorksets());

function flush() {
  writeWorksets(worksets.value);
}

function newId() {
  return `ws-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 6)}`;
}

/** 名字取默认值时不要撞车：`生产巡检`、`生产巡检 2`… */
function uniqueName(base: string) {
  const used = new Set(worksets.value.map((w) => w.name));
  if (!used.has(base)) return base;
  for (let i = 2; i < 100; i += 1) {
    const name = `${base} ${i}`;
    if (!used.has(name)) return name;
  }
  return `${base} ${Date.now()}`;
}

/**
 * 用一批会话 id 建工作集。去重、去掉不存在的会话，空的一律不建。
 *
 * 返回建好的那条，或 null（没有可存的会话）。
 */
export function createWorkset(name: string, sessionIds: string[]): Workset | null {
  const alive = new Set(store.sessions.map((s) => s.id));
  const ids = [...new Set(sessionIds.filter((id) => alive.has(id)))].slice(0, WORKSET_MAX);
  if (!ids.length) return null;
  const ws: Workset = { id: newId(), name: uniqueName(name.trim() || "工作集"), sessionIds: ids };
  worksets.value = [ws, ...worksets.value];
  flush();
  return ws;
}

/** 从当前打开的标签建：这是最容易想到的「把现在这一屏存下来」 */
export function createWorksetFromTabs(name?: string): Workset | null {
  const ids = store.tabs.map((t) => t.id);
  return createWorkset(name ?? `工作集 ${worksets.value.length + 1}`, ids);
}

/** 从一个分组建：把该分组（含子分组）下的会话全收进来 */
export function createWorksetFromGroup(groupPath: string, name?: string): Workset | null {
  const ids = store.sessions.filter((s) => underGroup(s.group ?? "", groupPath)).map((s) => s.id);
  return createWorkset((name ?? groupPath.split("/").pop()) || groupPath, ids);
}

/** 删一条 */
export function removeWorkset(id: string) {
  worksets.value = worksets.value.filter((w) => w.id !== id);
  flush();
}

/** 改名（空名不生效） */
export function renameWorkset(id: string, name: string) {
  const next = name.trim();
  if (!next) return;
  worksets.value = worksets.value.map((w) => (w.id === id ? { ...w, name: next } : w));
  flush();
}

export interface OpenWorksetResult {
  opened: number;
  /** 已经不存在的会话 id，界面据此提示「有 N 台已不在主机库」 */
  missing: string[];
}

/**
 * 打开一个工作集：缺的跳过，已开的只切过去（`openSession` 自己保证不重复开标签）。
 *
 * 不并发、不批量执行 —— 工作集管的是「把这几个标签摆出来」，
 * 真要同时跑命令是「批量执行」那页的事。
 */
export function openWorkset(id: string): OpenWorksetResult {
  const ws = worksets.value.find((w) => w.id === id);
  if (!ws) return { opened: 0, missing: [] };

  let opened = 0;
  const missing: string[] = [];
  for (const sid of ws.sessionIds) {
    const meta = store.sessions.find((s) => s.id === sid);
    if (!meta) {
      missing.push(sid);
      continue;
    }
    openSession(meta);
    opened += 1;
  }
  return { opened, missing };
}
