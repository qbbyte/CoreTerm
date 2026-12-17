import { computed, onBeforeUnmount, onMounted, ref, type Ref } from "vue";

import { visibleRangeByOffsets } from "../utils/virtual";

/**
 * 变高行的虚拟滚动：只渲染可视区（含上下 overscan）内的行。
 *
 * 和 `useVirtualList` 的区别只有一点：行高不固定。主机库把分组标题（34px）与
 * 主机行（44px）拍在同一个数组里，用固定行高算窗口会让下边界一路漂移。
 * 这里改成前缀和 + 二分，其余（内联总高、窗口 translateY）保持不变。
 */
export function useVariableList<T>(items: Ref<T[]>, heightOf: (item: T) => number, overscan = 4) {
  const el = ref<HTMLElement | null>(null);
  const scrollTop = ref(0);
  const viewportH = ref(0);
  let ro: ResizeObserver | null = null;

  /** 前缀和：`tops[i]` 是第 i 行的顶边，末位是内容总高 */
  const tops = computed(() => {
    const list = items.value;
    const out = new Array<number>(list.length + 1);
    out[0] = 0;
    for (let i = 0; i < list.length; i += 1) out[i + 1] = out[i] + heightOf(list[i]);
    return out;
  });

  /** 撑开滚动条用的总高度 */
  const bodyH = computed(() => tops.value[tops.value.length - 1] ?? 0);
  const range = computed(() =>
    visibleRangeByOffsets(tops.value, scrollTop.value, viewportH.value, overscan)
  );
  const slice = computed(() => items.value.slice(range.value.start, range.value.end));
  /** 窗口相对滚动内容顶部的偏移 */
  const offsetY = computed(() => tops.value[range.value.start] ?? 0);

  function onScroll() {
    scrollTop.value = el.value?.scrollTop ?? 0;
  }

  function resetScroll() {
    if (el.value) el.value.scrollTop = 0;
    scrollTop.value = 0;
  }

  /** 把某一行滚进视口（新建分组后要让人看见它落在哪） */
  function scrollToIndex(i: number, pad = 64) {
    const node = el.value;
    const top = tops.value[i];
    if (!node || top === undefined) return;
    node.scrollTop = Math.max(0, top - pad);
    scrollTop.value = node.scrollTop;
  }

  function measure() {
    viewportH.value = el.value?.clientHeight ?? 0;
  }

  onMounted(() => {
    if (!el.value) return;
    measure();
    ro = new ResizeObserver(measure);
    ro.observe(el.value);
  });

  onBeforeUnmount(() => {
    ro?.disconnect();
    ro = null;
  });

  return { el, range, slice, offsetY, bodyH, onScroll, resetScroll, scrollToIndex };
}
