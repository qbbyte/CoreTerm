/**
 * 主机库的筛选状态：看全部、还是只看最近连接；以及分组的收起集合。
 *
 * 主机库没有侧边分组树了（分组直接铺成表里的标题行），所以这里不再产出「树行」，
 * 只留筛选值、分组树本身、收起集合。节点上的改名 / 新建 / 删除见 useHostGroupEditor。
 */

import { computed, ref, watch } from "vue";

import { store } from "../store";
import { groupTree } from "../utils/groups";
import type { SessionMeta } from "../types";

/** 「最近连接」伪筛选项：不在真实分组树里，由成功连接时记录的顺序推导 */
export const RECENT_FILTER = "__recent__";

export function useHostTree() {
  /** `*` 全部；`__recent__` 只看最近连接 */
  const filter = ref("*");

  const tree = computed(() => groupTree(store.sessions, store.emptyGroups, store.groupOrder));

  /** 最近连接：只保留仍存在的会话，删掉的自动从列表里消失 */
  const recentSessions = computed(() =>
    store.ui.recent
      .map((id) => store.sessions.find((s) => s.id === id))
      .filter((s): s is SessionMeta => !!s)
  );

  /** 会话 id → 最近一次连接的名次，越小越近 */
  const recentRank = computed(() => {
    const m = new Map<string, number>();
    store.ui.recent.forEach((id, i) => m.set(id, i));
    return m;
  });

  /** 收起的目录路径；空集合就是全展开 */
  const collapsed = ref<Set<string>>(new Set());

  function toggleNode(path: string) {
    const next = new Set(collapsed.value);
    if (next.has(path)) next.delete(path);
    else next.add(path);
    collapsed.value = next;
  }

  // 最近连接清空（会话全被删了）时，「最近连接」这个筛选项也没了，退回全部
  watch(recentSessions, (list) => {
    if (!list.length && filter.value === RECENT_FILTER) filter.value = "*";
  });

  return { filter, tree, recentSessions, recentRank, collapsed, toggleNode };
}
