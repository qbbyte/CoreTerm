/**
 * 主机库左侧的分组树与筛选状态。
 *
 * 树 = 会话推导出来的层级 + 用户手动建的空目录；顺序还会叠一份手动排序。
 * 这里只管「看什么、怎么筛」，不碰节点上的改名 / 删除动作（见 useHostGroupEditor）。
 */

import { computed, ref, watch } from "vue";

import { store } from "../store";
import { groupTree, type GroupNode } from "../utils/groups";
import type { SessionMeta } from "../types";

/** 「最近连接」伪分组的筛选值：不在真实目录树里，由成功连接时记录的顺序推导 */
export const RECENT_FILTER = "__recent__";

export function useHostTree() {
  /** `*` 全部；`""` 未分组；其余是分组完整路径（含子树）；`__recent__` 是最近连接的伪分组 */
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

  /** 分组树占 196px，窄工作区默认收起来，把宽度还给地址列 */
  const treeOpen = ref(typeof window === "undefined" ? true : window.innerWidth >= 900);

  /** 拍平成行来渲染：有展开/收起，就不必写递归组件 */
  const treeRows = computed(() => {
    const out: (GroupNode & { kids: boolean })[] = [];
    const walk = (nodes: GroupNode[]) => {
      for (const n of nodes) {
        out.push({ ...n, kids: n.children.length > 0 });
        if (n.children.length && !collapsed.value.has(n.path)) walk(n.children);
      }
    };
    walk(tree.value);
    return out;
  });

  function toggleNode(path: string) {
    const next = new Set(collapsed.value);
    if (next.has(path)) next.delete(path);
    else next.add(path);
    collapsed.value = next;
  }

  function pick(path: string) {
    filter.value = filter.value === path ? "*" : path;
  }

  // 选中的目录被删空（最后一台主机移走后）就退回「全部」，不留空表
  watch(tree, (nodes) => {
    if (filter.value === "*" || filter.value === RECENT_FILTER) return;
    const alive = (list: GroupNode[]): boolean =>
      list.some((n) => n.path === filter.value || alive(n.children));
    if (!alive(nodes)) filter.value = "*";
  });

  // 最近连接清空（会话全被删了）时，「最近连接」这个筛选项也没了，退回全部
  watch(recentSessions, (list) => {
    if (!list.length && filter.value === RECENT_FILTER) filter.value = "*";
  });

  /** 顶栏那句「在哪个目录里」，多级路径下必须显式说清楚 */
  const filterLabel = computed(() => {
    if (filter.value === "*") return "全部主机";
    if (filter.value === RECENT_FILTER) return "最近连接";
    if (filter.value === "") return "未分组";
    return filter.value;
  });

  return {
    filter,
    tree,
    recentSessions,
    recentRank,
    collapsed,
    treeOpen,
    treeRows,
    toggleNode,
    pick,
    filterLabel,
  };
}
