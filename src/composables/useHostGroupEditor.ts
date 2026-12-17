/**
 * 主机库的错误分组编辑：新建分组（可指定父级）、改名、解散 / 删除空目录。
 *
 * 只管「正在编辑哪个节点、编辑中的文本、提交后落到 store」；
 * 收起集合由 useHostTree 持有，通过参数传入（新建在折叠的分组里要先展开它）。
 * 新建成功后怎么让人看见它（滚动、闪一下）交给页面，这里不碰 DOM。
 */

import { nextTick, ref, type Ref } from "vue";

import { createGroup, dissolveGroup, renameGroup } from "../store";
import { joinGroup, splitGroup } from "../utils/groups";

export interface GroupEditorOptions {
  /** 收起的目录集合（新建多级目录后展开到它这一层） */
  collapsed: Ref<Set<string>>;
  /** 挂起应用内确认弹窗：标题、说明、确认后执行的动作、确认按钮文案 */
  confirmThen: (title: string, detail: string, run: () => unknown, confirmText?: string) => void;
  /** 新建成功后的回调：页面据此滚动到新标题 */
  onCreated?: (path: string) => void;
}

export function useHostGroupEditor({ collapsed, confirmThen, onCreated }: GroupEditorOptions) {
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
  /** 新分组挂在哪一级下面；空串是根级 */
  const createParent = ref("");
  const newGroupText = ref("");
  const newGroupEl = ref<HTMLInputElement | null>(null);

  function beginCreate(parent = "") {
    creating.value = true;
    createParent.value = parent;
    newGroupText.value = "";
    // 在折叠着的分组里新建：先展开，否则输入框在收起来的区域里看不见
    if (parent) {
      const open = new Set(collapsed.value);
      open.delete(parent);
      collapsed.value = open;
    }
    nextTick(() => newGroupEl.value?.focus());
  }

  function cancelCreate() {
    creating.value = false;
    createParent.value = "";
    newGroupText.value = "";
  }

  /** 建完直接露出它：空分组建出来看不见等于没建 */
  function commitCreate() {
    const name = newGroupText.value.trim();
    const parent = createParent.value;
    cancelCreate();
    if (!name) return;
    const path = createGroup(joinGroup(parent, name));
    if (!path) return;
    // 多级目录的祖先可能正收着，展开到它这一层
    const open = new Set(collapsed.value);
    let acc = "";
    for (const part of splitGroup(path)) {
      acc = acc ? `${acc}/${part}` : part;
      open.delete(acc);
    }
    collapsed.value = open;
    onCreated?.(path);
  }

  /** 三种情况说法不同：组里有主机是「解散」，只有空子目录是「删除目录」，都没有才是「空目录」 */
  function dissolve(path: string, total: number, kids = false) {
    const title = total
      ? `解散目录「${path}」？`
      : kids
        ? `删除目录「${path}」？`
        : `删除空目录「${path}」？`;
    const detail = total
      ? `组内 ${total} 台主机退回「未分组」，主机本身不删除。`
      : kids
        ? "目录里没有主机，它和下面所有空子目录的记录一起删掉。"
        : "目录里没有主机，只删掉这条目录记录。";
    confirmThen(title, detail, () => dissolveGroup(path), total ? "解散" : "删除");
  }

  return {
    renaming,
    renameText,
    renameEl,
    beginRename,
    commitRename,
    creating,
    createParent,
    newGroupText,
    newGroupEl,
    beginCreate,
    cancelCreate,
    commitCreate,
    dissolve,
  };
}
