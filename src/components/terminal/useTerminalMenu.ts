/**
 * 终端右键菜单与剪贴板：复制选区、粘贴、全选、清屏、打开查找。
 *
 * 粘贴统一走 `term.paste()`，这样远端开了 bracketed paste 也不会被拆成
 * 逐字符输入（vim 的自动缩进、shell 的补全都会被坑到）。
 */

import type { ShallowRef } from "vue";
import { ref } from "vue";
import type { Terminal } from "@xterm/xterm";
import { readText, writeText } from "@tauri-apps/plugin-clipboard-manager";
import { errText } from "../../utils/error";

export type MenuAction =
  "copy" | "paste" | "selectAll" | "clear" | "search" | "history" | "snippets" | "broadcast";

/** 菜单宽高：宽度固定，高度按 8 项 × 28px + 两条分隔线 + 上下 padding 估 */
const MENU_WIDTH = 180;
const MENU_HEIGHT = 8 * 28 + 18;

export function useTerminalMenu(opts: {
  term: ShallowRef<Terminal | null>;
  onError: (msg: string) => void;
  openSearch: () => void;
}) {
  /** 右键菜单坐标（fixed，相对视口） */
  const menu = ref<{ x: number; y: number } | null>(null);

  async function copySelection() {
    const sel = opts.term.value?.getSelection() ?? "";
    if (!sel) return;
    try {
      await writeText(sel);
    } catch (e) {
      opts.onError(errText(e, "复制失败"));
    }
  }

  async function pasteFromClipboard() {
    try {
      const text = await readText();
      if (text) opts.term.value?.paste(text);
    } catch (e) {
      opts.onError(errText(e, "读取剪贴板失败"));
    }
  }

  function openMenu(e: MouseEvent) {
    e.preventDefault();
    // 估个尺寸先夹住，避免菜单顶出窗口
    menu.value = {
      x: Math.min(e.clientX, window.innerWidth - MENU_WIDTH - 8),
      y: Math.min(e.clientY, window.innerHeight - MENU_HEIGHT - 8),
    };
  }

  function menuAction(action: MenuAction) {
    menu.value = null;
    if (action === "copy") void copySelection();
    else if (action === "paste") void pasteFromClipboard();
    else if (action === "selectAll") opts.term.value?.selectAll();
    else if (action === "clear") opts.term.value?.clear();
    else if (action === "search") opts.openSearch();
    // snippets / broadcast 由调用方接管，这里不处理
    // 粘贴要把焦点留给后续的终端输入，其余动作都收回焦点
    if (action !== "paste") opts.term.value?.focus();
  }

  return { menu, openMenu, menuAction, copySelection, pasteFromClipboard };
}
