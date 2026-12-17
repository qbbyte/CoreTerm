/**
 * 「哪些目录是收起的」—— 左列窄树与主机库表格各用一份，落 localStorage。
 *
 * 为什么不是 store 里的一个 ref：折叠是纯界面状态，两处用途不同（一处用来切机器，
 * 一处用来管理），共用一份会互相打扰；写回又是低频动作，没必要进全局状态。
 *
 * 写回做了 160ms 防抖：键盘 ← → 连按会连着 toggle，没必要每次敲一次 localStorage；
 * 组件卸载时补一次 flush，免得最后一下丢掉。
 */

import { onBeforeUnmount, ref } from "vue";
import { readCollapsedGroups, writeCollapsedGroups, type CollapsedGroups } from "../stores/persist";

const FLUSH_DELAY = 160;

export function useCollapsedGroups(kind: keyof CollapsedGroups) {
  const collapsed = ref<Set<string>>(new Set(readCollapsedGroups()[kind]));
  let timer: number | null = null;

  /** 立刻落盘：先读回整份再替换自己那一半，另一半是别处写的，不能覆盖 */
  function flush() {
    if (timer !== null) {
      window.clearTimeout(timer);
      timer = null;
    }
    const all = readCollapsedGroups();
    all[kind] = [...collapsed.value];
    writeCollapsedGroups(all);
  }

  function schedule() {
    if (timer !== null) window.clearTimeout(timer);
    timer = window.setTimeout(() => {
      timer = null;
      flush();
    }, FLUSH_DELAY);
  }

  /** 折叠 / 展开一个路径，返回之后是否处于收起状态 */
  function toggle(path: string): boolean {
    const next = new Set(collapsed.value);
    const closed = !next.has(path);
    if (closed) next.add(path);
    else next.delete(path);
    collapsed.value = next;
    schedule();
    return closed;
  }

  /**
   * 目录被删 / 改名之后，把不再存在的路径剪掉。
   * 不剪的话 localStorage 里会攒下一堆对不上的路径，虽然不影响显示。
   */
  function prune(alive: Iterable<string>) {
    const keep = new Set(alive);
    const next = new Set([...collapsed.value].filter((p) => keep.has(p)));
    if (next.size === collapsed.value.size) return;
    collapsed.value = next;
    schedule();
  }

  onBeforeUnmount(flush);

  return { collapsed, toggle, prune, flush };
}
