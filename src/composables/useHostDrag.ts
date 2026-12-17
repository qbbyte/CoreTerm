/**
 * 主机库的指针拖拽：把主机拖进目录、把目录拖到别的目录或根级。
 *
 * 不用 HTML5 的 dragstart / drop：Windows 上 Tauri 必须开着原生文件拖放
 * （SFTP 从资源管理器拖文件上传靠它），而 WebView2 会连带把页面内的 HTML5
 * 拖拽吞掉，主机就拖不进目录。改成自己跟鼠标走：按下记起点，越过阈值才算
 * 拖拽，松手时用坐标反查投放目标（`[data-drop]` / `[data-drop-path]`）。
 */

import { onBeforeUnmount, ref } from "vue";

import { moveGroup, regroupSessions } from "../store";
import { assignPlan, isInside } from "../utils/groups";

export type DragPayload =
  { kind: "session"; id: string; label: string } | { kind: "group"; path: string };

/** 位移小于这个值就当点击，避免手抖把「打开」变成「拖动」 */
const DRAG_THRESHOLD = 4;

/**
 * 贴边自动滚动：指针进到可滚动容器的上下 EDGE 像素内就开始滚，
 * 越靠边越快（每帧最多 SPEED_MAX 像素）。
 *
 * 树改成虚拟滚动以后，视口外那一行根本没挂到 DOM 上，`elementFromPoint`
 * 永远找不到它 —— 不给拖拽留个自动滚动，几千台机器就只能拖到眼前那几十行里。
 * 滚动之后指针位置没变、但下面已经是另一行了，所以每滚一帧要重新命中一次。
 */
const EDGE = 28;
const SPEED_MAX = 14;

/**
 * 上一次拖动的结束时间。
 *
 * 不能只用一个布尔标志：拖动没落在任何目录上时也要吞掉这次点击，而 WebView2 的
 * click 可能比 mouseup 晚一拍，用时间戳判断最稳。250ms 足够覆盖，又不会挡住
 * 用户紧接着的第二次正常点击。
 */
const CLICK_AFTER_DRAG_MS = 250;

/** 从指针下的元素往上找第一个「真能滚」的祖先 */
function findScroller(from: Element | null): HTMLElement | null {
  let n: Element | null = from;
  while (n && n !== document.body && n !== document.documentElement) {
    if (n instanceof HTMLElement) {
      const oy = getComputedStyle(n).overflowY;
      if ((oy === "auto" || oy === "scroll") && n.scrollHeight > n.clientHeight + 1) return n;
    }
    n = n.parentElement;
  }
  return null;
}

export function useHostDrag() {
  /** 正在拖的东西；`null` 表示没在拖 */
  const drag = ref<DragPayload | null>(null);
  /** 当前悬停的投放目标；`__root__` 表示「全部主机」那一行（拖目录到根级） */
  const hoverPath = ref<string | null>(null);
  /** 跟手的标签：没有原生 drag image，自己画一个 */
  const ghost = ref<{ x: number; y: number; label: string } | null>(null);
  /** 已按下但还没越过阈值 —— 此时仍然是普通点击 */
  let press: { x: number; y: number; payload: DragPayload } | null = null;
  let dragEndedAt = 0;
  /** 指针位置：自动滚动时指针不动，命中判定要用最后一次的坐标 */
  let pointer = { x: 0, y: 0 };
  /** 拖动过程中指针所在的可滚动容器与滚动帧回调 */
  let scroller: HTMLElement | null = null;
  let raf = 0;

  /**
   * 这个投放目标能不能接住当前拖的东西。
   *
   * 根级（`全部主机` 那个 chip）：拖目录过来是「挪到根级」，拖主机过来是「移出分组」。
   *
   * 目录不能拖进自己肚子里 —— 路径前缀替换会把整棵树搬到一个已经不存在的位置，
   * 看起来像"分组凭空消失"，实际是数据被搬没了。
   */
  function canDrop(path: string, kind: "session" | "group" | "root"): boolean {
    const d = drag.value;
    if (!d) return false;
    if (kind === "root") return true;
    if (d.kind === "session") return true;
    return d.path !== path && !isInside(path, d.path);
  }

  function beginPress(e: MouseEvent, payload: DragPayload | null) {
    if (e.button !== 0 || !payload) return;
    // 按钮与输入框上的按下归它们自己处理
    if ((e.target as HTMLElement).closest("button, input, a")) return;
    // 阻止随拖动选中文字；不影响后续 click
    e.preventDefault();
    press = { x: e.clientX, y: e.clientY, payload };
    window.addEventListener("mousemove", onPressMove);
    window.addEventListener("mouseup", onPressUp);
  }

  /**
   * 指针下面是哪个投放目标。
   * 浮层不接收指针事件，因此这里拿到的一定是下面的行 / 目录节点。
   */
  function hitTest(): Element | null {
    const el = document.elementFromPoint(pointer.x, pointer.y);
    const node = el?.closest<HTMLElement>("[data-drop]");
    let next: string | null = null;
    if (node) {
      if (node.dataset.drop === "root") {
        if (canDrop("", "root")) next = "__root__";
      } else {
        const path = node.dataset.dropPath ?? "";
        if (canDrop(path, "group")) next = path;
      }
    }
    hoverPath.value = next;
    return el;
  }

  /** 贴在容器上下边缘时按帧滚，每滚一帧重算一次投放目标（指针没动，下面换行了） */
  function autoScroll() {
    raf = 0;
    if (!drag.value || !scroller) return;
    const r = scroller.getBoundingClientRect();
    let dy = 0;
    if (pointer.y < r.top + EDGE) {
      dy = -Math.ceil(((r.top + EDGE - pointer.y) / EDGE) * SPEED_MAX);
    } else if (pointer.y > r.bottom - EDGE) {
      dy = Math.ceil(((pointer.y - (r.bottom - EDGE)) / EDGE) * SPEED_MAX);
    }
    if (!dy) return;
    const before = scroller.scrollTop;
    scroller.scrollTop = before + dy;
    // 到底 / 到顶时不再空转，等下一次 mousemove 重新起帧
    if (scroller.scrollTop === before) return;
    hitTest();
    raf = requestAnimationFrame(autoScroll);
  }

  function onPressMove(e: MouseEvent) {
    if (!press) return;
    if (!drag.value) {
      if (
        Math.abs(e.clientX - press.x) < DRAG_THRESHOLD &&
        Math.abs(e.clientY - press.y) < DRAG_THRESHOLD
      ) {
        return;
      }
      drag.value = press.payload;
      document.body.classList.add("is-dragging");
    }
    pointer = { x: e.clientX, y: e.clientY };
    ghost.value = {
      x: e.clientX,
      y: e.clientY,
      label: press.payload.kind === "session" ? press.payload.label : press.payload.path,
    };
    scroller = findScroller(hitTest());
    if (scroller && !raf) raf = requestAnimationFrame(autoScroll);
  }

  function onPressUp() {
    const moved = !!drag.value;
    const target = hoverPath.value;
    const d = drag.value;
    cleanupPress();
    if (!moved || !d) {
      // 没越过阈值：这是一次普通点击，放行
      return;
    }
    // 只要真的拖过，无论有没有落点都挡掉紧随其后的 click：
    // 没找到目录时松手也不该顺手打开会话
    dragEndedAt = performance.now();
    if (target === null) return;
    if (d.kind === "session") {
      if (target !== "__root__") void regroupSessions(assignPlan([d.id], target));
    } else {
      void moveGroup(d.path, target === "__root__" ? "" : target);
    }
  }

  /** 拖动刚结束时的点击只用来收尾，不触发任何跳转 */
  function isClickAfterDrag(): boolean {
    return performance.now() - dragEndedAt < CLICK_AFTER_DRAG_MS;
  }

  function cleanupPress() {
    press = null;
    drag.value = null;
    hoverPath.value = null;
    ghost.value = null;
    scroller = null;
    if (raf) cancelAnimationFrame(raf);
    raf = 0;
    document.body.classList.remove("is-dragging");
    window.removeEventListener("mousemove", onPressMove);
    window.removeEventListener("mouseup", onPressUp);
  }

  onBeforeUnmount(cleanupPress);

  return { drag, hoverPath, ghost, beginPress, isClickAfterDrag };
}
