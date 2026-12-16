/**
 * 分组目录：空目录的持久化、同级手动顺序，以及「目录级」的移动 / 改名 / 解散。
 *
 * 主机属于哪个分组仍然只是会话上的一个字符串（见 `utils/groups.ts`）；
 * 这里额外维护会话表达不了的两件事：没有主机的空目录、同级目录的手动顺序。
 * 目录操作必须两边一起改，否则会出现「目录搬走了、空子目录留在原地」这种断枝。
 */

import {
  dissolvePlan,
  groupTree,
  isInside,
  joinGroup,
  leafName,
  movePlan,
  normalizeGroup,
  parentOf,
  rebase,
  renamePlan,
  underGroup,
} from "../utils/groups";
import { writeEmptyGroups, writeGroupOrder } from "./persist";
import { regroupSessions } from "./session";
import { store } from "./state";

/** 这个路径下有没有东西：主机或空目录都算 */
export function groupExists(path: string): boolean {
  const p = normalizeGroup(path);
  if (!p) return false;
  if (
    store.emptyGroups.some((g) => normalizeGroup(g) === p || normalizeGroup(g).startsWith(`${p}/`))
  ) {
    return true;
  }
  return store.sessions.some((s) => underGroup(s.group ?? "", p));
}

function saveEmpty(list: string[]) {
  store.emptyGroups = list;
  writeEmptyGroups(list);
}

function saveOrder(order: Record<string, string[]>) {
  store.groupOrder = order;
  writeGroupOrder(order);
}

/** 空目录记录整体跟着目录搬家：`from` 子树里的每条路径都按同一规则重写 */
function rebaseEmpty(from: string, to: string) {
  const next: string[] = [];
  for (const raw of store.emptyGroups) {
    const path = normalizeGroup(raw);
    if (!path) continue;
    const moved =
      path === from || path.startsWith(`${from}/`) ? normalizeGroup(rebase(path, from, to)) : path;
    if (moved && !next.includes(moved)) next.push(moved);
  }
  saveEmpty(next);
}

/** 顺序表里的键与兄弟名一起改：改名后父级顺序里还是旧名字就白排了 */
function rebaseOrder(from: string, to: string) {
  const next: Record<string, string[]> = {};
  for (const [key, names] of Object.entries(store.groupOrder)) {
    const movedKey =
      key === from || (from && key.startsWith(`${from}/`)) ? rebase(key, from, to) : key;
    next[movedKey] = names;
  }
  const parent = parentOf(from);
  const oldName = leafName(from);
  const newName = leafName(to);
  const list = next[parent];
  if (list && oldName) next[parent] = list.map((n) => (n === oldName ? newName : n));
  saveOrder(next);
}

/**
 * 某一层目录当前的显示顺序（含手工顺序与拼音兜底），「未分组」不算
 */
function siblingNames(parent: string): string[] {
  const nodes = groupTree(store.sessions, store.emptyGroups, store.groupOrder);
  if (!parent) return nodes.filter((n) => n.path !== "").map((n) => n.name);
  const stack = [...nodes];
  while (stack.length) {
    const n = stack.shift()!;
    if (n.path === parent) return n.children.map((c) => c.name);
    stack.push(...n.children);
  }
  return [];
}

/**
 * 新建一个空目录；名字里可以带 `/` 一次建出多层（`生产/华东`）。
 *
 * 返回实际建出来的完整路径，名字为空或目录已存在则返回空串。
 */
export function createGroup(name: string): string {
  const full = normalizeGroup(name);
  if (!full || groupExists(full)) return "";
  saveEmpty([...store.emptyGroups, full]);
  return full;
}

/** 只删目录记录（主机自身的分组不动）：解散与「删掉空目录」共用 */
export function forgetGroup(path: string) {
  const p = normalizeGroup(path);
  if (!p) return;
  const rest = store.emptyGroups.filter((g) => {
    const n = normalizeGroup(g);
    return !(n === p || n.startsWith(`${p}/`));
  });
  if (rest.length !== store.emptyGroups.length) saveEmpty(rest);

  const order: Record<string, string[]> = {};
  const parent = parentOf(p);
  const leaf = leafName(p);
  for (const [key, names] of Object.entries(store.groupOrder)) {
    if (key === p || key.startsWith(`${p}/`)) continue;
    order[key] = key === parent ? names.filter((n) => n !== leaf) : names;
  }
  saveOrder(order);
}

/** 解散目录：组内主机全部退回「未分组」，空目录记录一并清掉 */
export async function dissolveGroup(path: string) {
  const p = normalizeGroup(path);
  if (!p) return 0;
  const changed = await regroupSessions(dissolvePlan(store.sessions, p));
  forgetGroup(p);
  return changed;
}

/** 把目录挪到 `parent` 底下（空串 = 根级） */
export async function moveGroup(path: string, parent: string) {
  const from = normalizeGroup(path);
  if (!from) return;
  const leaf = leafName(from);
  const to = joinGroup(parent, leaf);
  if (!leaf || to === from || isInside(to, from)) return;
  await regroupSessions(movePlan(store.sessions, from, parent));
  rebaseEmpty(from, to);
  rebaseOrder(from, to);
}

/** 同父级改名，子树一起走；撞上同名目录等于合并 */
export async function renameGroup(path: string, name: string) {
  const p = normalizeGroup(path);
  const n = normalizeGroup(name);
  if (!p || !n || n === leafName(p)) return;
  const to = joinGroup(parentOf(p), n);
  await regroupSessions(renamePlan(store.sessions, p, n));
  rebaseEmpty(p, to);
  rebaseOrder(p, to);
}

/** 同级上下挪一位（step = -1 上移 / 1 下移）；到边界就什么都不做 */
export function reorderGroup(path: string, step: -1 | 1) {
  const p = normalizeGroup(path);
  if (!p) return;
  const parent = parentOf(p);
  const names = siblingNames(parent);
  const i = names.indexOf(leafName(p));
  const j = i + step;
  if (i < 0 || j < 0 || j >= names.length) return;
  [names[i], names[j]] = [names[j], names[i]];
  saveOrder({ ...store.groupOrder, [parent]: names });
}
