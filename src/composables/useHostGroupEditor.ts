/**
 * 主机库分组树的就地编辑：新建目录、改名、解散 / 删除空目录。
 *
 * 只管「正在编辑哪个节点、编辑中的文本、提交后落到 store」；
 * 筛选值、收起集合由 useHostTree 持有，通过参数传入（新建完要展开并选中它）。
 */

import { nextTick, ref, type Ref } from "vue";

import { createGroup, dissolveGroup, renameGroup } from "../store";
import { splitGroup } from "../utils/groups";

export interface GroupEditorOptions {
  /** 当前筛选的分组路径（新建目录后切到新目录） */
  filter: Ref<string>;
  /** 收起的目录集合（新建多级目录后展开到它这一层） */
  collapsed: Ref<Set<string>>;
  /** 挂起应用内确认弹窗：标题、说明、确认后执行的动作 */
  confirmThen: (title: string, detail: string, run: () => unknown) => void;
}

export function useHostGroupEditor({ filter, collapsed, confirmThen }: GroupEditorOptions) {
  /** 正在改名的路径；`null` 表示没有在改名。不能用空串当"没在改名" —— 未分组节点的 path 就是空串 */
  const renaming = ref<string | null>(null);
  const renameText = ref("");
  /** 改名输入框；只可能有一个，直接拿 DOM 引用做聚焦与全选 */
  const renameEl = ref<HTMLInputElement | null>(null);

  function beginRename(path: string) {
    renaming.value = path;
    renameText.value = splitGroup(path).slice(-1)[0];
    nextTick(() => renameEl.value?.select());
  }

  async function commitRename() {
    const path = renaming.value;
    const name = renameText.value.trim();
    renaming.value = null;
    if (path === null || !name) return;
    await renameGroup(path, name);
  }

  const creating = ref(false);
  const newGroupText = ref("");
  const newGroupEl = ref<HTMLInputElement | null>(null);

  function beginCreate() {
    creating.value = true;
    newGroupText.value = "";
    nextTick(() => newGroupEl.value?.focus());
  }

  /** 建完直接选中它：空目录建出来看不见等于没建 */
  function commitCreate() {
    const name = newGroupText.value.trim();
    creating.value = false;
    newGroupText.value = "";
    if (!name) return;
    const path = createGroup(name);
    if (!path) return;
    // 多级目录的祖先可能正收着，展开到它这一层
    const open = new Set(collapsed.value);
    let acc = "";
    for (const part of splitGroup(path)) {
      acc = acc ? `${acc}/${part}` : part;
      open.delete(acc);
    }
    collapsed.value = open;
    filter.value = path;
  }

  /** 解散有主机的目录 / 删除空目录：先弹应用内确认，把后果说清楚 */
  function dissolve(path: string, total: number) {
    confirmThen(
      total ? `解散目录「${path}」？` : `删除空目录「${path}」？`,
      total
        ? `组内 ${total} 台主机退回「未分组」，主机本身不删除。`
        : "目录里没有主机，只删掉这条目录记录。",
      () => dissolveGroup(path)
    );
  }

  return {
    renaming,
    renameText,
    renameEl,
    beginRename,
    commitRename,
    creating,
    newGroupText,
    newGroupEl,
    beginCreate,
    commitCreate,
    dissolve,
  };
}
