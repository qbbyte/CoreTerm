/**
 * 单个标签的 xterm 实例：创建、addon 装配、主题与字体同步、尺寸观察、销毁。
 *
 * 这里只关心「终端本身」，不碰连接状态 —— 需要 sessionId 的地方走 `getSessionId`，
 * 由组件把当前会话 id 递进来。这样拆出去之后，连接与重连逻辑可以独立演进。
 */

import type { Ref, ShallowRef } from "vue";
import { computed, nextTick, onBeforeUnmount, onMounted, watch } from "vue";
import type { ILink, ILinkProvider, Terminal as TermType } from "@xterm/xterm";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import { WebLinksAddon } from "@xterm/addon-web-links";
import { Unicode11Addon } from "@xterm/addon-unicode11";
import { WebglAddon } from "@xterm/addon-webgl";
import { SearchAddon } from "@xterm/addon-search";
import "@xterm/xterm/css/xterm.css";
import { openUrl } from "@tauri-apps/plugin-opener";
import { ptyInput, ptyResize } from "../../api/ssh";
import {
  broadcastInput,
  createLineTracker,
  cycleTab,
  focusSessionSearch,
  jumpTab,
  quickConnect,
  recordCommand,
  revealRemotePath,
  setTermTheme,
  store,
} from "../../store";
import { scanLinks, type TermLink } from "../../utils/terminalLinks";

/** 深色终端：深灰底而非纯黑，降低眩光；暖白前景避免冷白发刺 */
const DARK_THEME = {
  background: "#0f1419",
  foreground: "#d6dde6",
  cursor: "#6cb6ff",
  cursorAccent: "#0f1419",
  selectionBackground: "#2a4463",
  black: "#2a2f36",
  red: "#f07178",
  green: "#8bd49c",
  yellow: "#e5b567",
  blue: "#6cb6ff",
  magenta: "#c792ea",
  cyan: "#4ec9b0",
  white: "#d6dde6",
  brightBlack: "#6b7785",
  brightRed: "#ff8b92",
  brightGreen: "#a5e6b8",
  brightYellow: "#f5cd7c",
  brightBlue: "#8ecbff",
  brightMagenta: "#dbb0f5",
  brightCyan: "#7ce0cc",
  brightWhite: "#f0f4f8",
};

/** Solarized Light：米黄纸感底 #fdf6e3，正文用 base00，靠色相分工而非亮度 */
const LIGHT_THEME = {
  background: "#fdf6e3",
  // 官方 base00 #657b83 在米黄底上只有 4.1:1，深一档到 base01 才过 4.5
  foreground: "#586e75",
  cursor: "#268bd2",
  cursorAccent: "#fdf6e3",
  selectionBackground: "#eee8d5",
  black: "#073642",
  red: "#dc322f",
  green: "#859900",
  yellow: "#b58900",
  blue: "#268bd2",
  magenta: "#d33682",
  cyan: "#2aa198",
  white: "#eee8d5",
  // bright 系列在浅底上要压暗才有对比；官方 color15 等于背景色，会直接隐形，这里改用 base01
  brightBlack: "#002b36",
  brightRed: "#cb4b16",
  brightGreen: "#586e75",
  brightYellow: "#657b83",
  brightBlue: "#839496",
  brightMagenta: "#6c71c4",
  brightCyan: "#93a1a1",
  brightWhite: "#586e75",
};

export interface TerminalRefs {
  term: ShallowRef<Terminal | null>;
  fit: ShallowRef<FitAddon | null>;
  search: ShallowRef<SearchAddon | null>;
}

export function useTerminalInstance(opts: {
  hostRef: Ref<HTMLDivElement | undefined>;
  refs: TerminalRefs;
  /** 当前标签是否可见：隐藏标签尺寸为 0，不能 fit */
  isActive: () => boolean;
  getSessionId: () => string;
  onCopy: () => void;
  onPaste: () => void;
  onOpenSearch: () => void;
  onError: (msg: string) => void;
  /** 按键拼行的当前状态，交给联想逻辑判断要不要给建议 */
  onLine?: (line: string, dirty: boolean) => void;
  /**
   * 按下 → 时先问一句有没有建议：返回非空表示已接受，这个键不能再发给 shell
   * （行尾按 → 在 shell 里本来也不产生动作，接过来不会改变行为）
   */
  takeSuggestion?: () => string;
  /** Ctrl+→：在几条候选里轮换，返回是否用掉了这个键 */
  cycleSuggestion?: () => boolean;
  /** 视口滚动时收起建议：灰字锚在光标格上，滚上去看历史时会悬在别人家命令后面 */
  onScroll?: () => void;
  /** 每次解析完一段输出：提示符重绘、换行都会改变光标位置，联想要跟着重算 */
  onRender?: () => void;
  /** Ctrl+Shift+H：开关命令历史条 */
  onHistory?: () => void;
}) {
  const { hostRef, refs } = opts;

  let ro: ResizeObserver | null = null;

  const isDark = computed(() => store.ui.termTheme === "dark");
  const currentTheme = computed(() => (isDark.value ? DARK_THEME : LIGHT_THEME));
  /** 深色靠 4.5 兜底；浅色放宽到 3，避免 xterm 把 Solarized 的柔和色改得面目全非 */
  const minContrast = computed(() => (isDark.value ? 4.5 : 3));

  function toggleTheme() {
    setTermTheme(isDark.value ? "light" : "dark");
  }

  /**
   * 把一行里的远端路径 / ssh 命令变成可点的链接。
   *
   * 本地标签没有远端，路径类链接直接不认（点了也没地方去）；`ssh` 命令照样认 ——
   * 在本地 shell 里粘贴一条 ssh 命令再点一下就连上，是这条功能最顺手的用法。
   */
  function makeLinkProvider(term: TermType): ILinkProvider {
    return {
      provideLinks(y, callback) {
        const line = term.buffer.active.getLine(y - 1)?.translateToString(true) ?? "";
        const remote = Boolean(opts.getSessionId());
        const links = scanLinks(line).filter((l) => l.kind === "ssh" || remote);
        if (!links.length) {
          callback(undefined);
          return;
        }
        callback(links.map((l) => toLink(l, y)));
      },
    };
  }

  function toLink(l: TermLink, y: number): ILink {
    return {
      // xterm 的列是 1 基、end 含；scanLinks 的 end 是开区间
      range: { start: { x: l.start + 1, y }, end: { x: l.end, y } },
      text: l.text,
      decorations: { pointerCursor: true, underline: true },
      activate: () => void activateLink(l),
    };
  }

  async function activateLink(l: TermLink) {
    if (l.kind === "ssh") {
      const target = `${l.user ? `${l.user}@` : ""}${l.host}${l.port ? `:${l.port}` : ""}`;
      const res = await quickConnect(target);
      if (!res.ok) opts.onError(res.error ?? `没能把 ${l.text} 解析成地址`);
      return;
    }
    const r = await revealRemotePath(l.path);
    if (r === "nosftp") opts.onError("SFTP 通道没开（本地标签或还没连上），路径没法定位");
    else if (r === "missing") opts.onError(`远端没有 ${l.path}`);
  }

  function initTerm() {
    if (!hostRef.value) return;
    const term = new Terminal({
      // Windows 自带 Cascadia Mono，优于回退到 Consolas；JetBrains Mono 装了就优先用
      fontFamily: `"${store.ui.termFont.family}",Consolas,ui-monospace,monospace`,
      fontSize: store.ui.termFont.size,
      fontWeight: "400",
      fontWeightBold: "600",
      lineHeight: 1.5,
      letterSpacing: 0.2,
      cursorBlink: true,
      // 浅色背景下 1px 竖线光标几乎看不见，改成实心块
      cursorStyle: "block",
      cursorInactiveStyle: "outline",
      scrollback: 10000,
      allowProposedApi: true,
      // 自动把过淡的 ANSI 色提亮到可读，避免灰字糊在底上
      minimumContrastRatio: minContrast.value,
      drawBoldTextInBrightColors: true,
      theme: currentTheme.value,
    });

    const fit = new FitAddon();
    term.loadAddon(fit);
    // Tauri webview 不实现 window.open，默认 handler 点了没反应，
    // 得显式交给系统浏览器。只放行 http/https：终端输出里的链接不可信，
    // 不让 file:// 或自定义 scheme 顺着这条路上桌。
    term.loadAddon(
      new WebLinksAddon((_event, uri) => {
        if (!/^https?:\/\//i.test(uri)) return;
        void openUrl(uri).catch(() => {});
      })
    );

    // 宽度表升级到 Unicode 11：中文、emoji、零宽字符的列宽才算得准
    const unicode11 = new Unicode11Addon();
    term.loadAddon(unicode11);
    term.unicode.activeVersion = "11";

    const search = new SearchAddon();
    term.loadAddon(search);

    // 远端路径与 ssh 命令可点：路径在左列 SFTP 里定位，ssh 命令直接开新标签。
    // URL 仍归 WebLinksAddon，这里不重复认（识别规则见 utils/terminalLinks.ts）。
    term.registerLinkProvider(makeLinkProvider(term));

    term.open(hostRef.value);
    fit.fit();

    // 大量输出时 DOM 渲染会掉帧，优先用 WebGL；拿不到上下文就静默回退
    try {
      const webgl = new WebglAddon();
      webgl.onContextLoss(() => {
        webgl.dispose();
      });
      term.loadAddon(webgl);
    } catch {
      // 显卡/驱动不支持时保持 Canvas/DOM 渲染，不影响使用
    }

    // 命令历史：把按键流拼回整行，只在按下回车且这一行确实是我们拼出来的才记。
    // 方向键召回、Tab 补全、Ctrl 组合键都会让这一行作废，宁可漏记也不记错。
    // 同一个拼行器顺带把"当前行"喂给联想逻辑，两件事共用一份状态，不会各算各的。
    const tracker = createLineTracker(recordCommand, opts.onLine);

    term.attachCustomKeyEventHandler((ev) => {
      if (ev.type !== "keydown") return true;
      const ctrl = ev.ctrlKey || ev.metaKey;
      // Ctrl+Shift+C/V：终端的复制粘贴标准键位
      if (ctrl && ev.shiftKey && ev.code === "KeyC") {
        opts.onCopy();
        return false;
      }
      if (ctrl && ev.shiftKey && ev.code === "KeyV") {
        opts.onPaste();
        return false;
      }
      // Ctrl+Tab / Alt+数字：切标签。直接在终端里处理并掐断冒泡，
      // 一是放行的话 Tab 会当补全发给远端，二是别让 App 的全局监听再切一次
      if (ctrl && ev.key === "Tab") {
        ev.preventDefault();
        ev.stopPropagation();
        cycleTab(ev.shiftKey ? -1 : 1);
        return false;
      }
      if (ev.altKey && !ctrl && /^Digit[1-9]$/.test(ev.code)) {
        ev.preventDefault();
        ev.stopPropagation();
        jumpTab(Number(ev.code.slice(5)) - 1);
        return false;
      }
      // 有选区时 Ctrl+C 复制，无选区则照常发送 SIGINT
      if (ctrl && !ev.shiftKey && !ev.altKey && ev.code === "KeyC" && term.hasSelection()) {
        opts.onCopy();
        return false;
      }
      if (ctrl && ev.code === "KeyF" && !ev.shiftKey) {
        opts.onOpenSearch();
        return false;
      }
      // Ctrl+K：命令面板。必须在终端里拦 —— readline 拿 Ctrl+K 当「删到行尾」，
      // 放行会先删掉半行命令又冒出个面板
      if (ctrl && !ev.shiftKey && !ev.altKey && ev.code === "KeyK") {
        ev.preventDefault();
        ev.stopPropagation();
        store.ui.paletteOpen = true;
        return false;
      }
      // Ctrl+Shift+F：搜会话。必须在这里掐断，否则控制字符会发给远端
      if (ctrl && ev.shiftKey && ev.code === "KeyF") {
        ev.preventDefault();
        ev.stopPropagation();
        focusSessionSearch();
        return false;
      }
      // Ctrl+Shift+H：命令历史。不用 Ctrl+R —— 那是 shell 自己的反向搜索
      if (ctrl && ev.shiftKey && ev.code === "KeyH") {
        opts.onHistory?.();
        return false;
      }
      // Ctrl+→：有多个候选时轮换下一个（行尾 Ctrl+→ 在 shell 里是"下一个单词"，
      // 只在确实有候选时才接管，否则原样放行）
      if (ctrl && ev.key === "ArrowRight") {
        if (opts.cycleSuggestion?.()) return false;
      }
      // →：行尾接受联想。没有建议就原样放行，交给 shell 处理光标
      if (ev.key === "ArrowRight" && !ctrl && !ev.altKey && !ev.shiftKey) {
        const tail = opts.takeSuggestion?.();
        if (tail) {
          const id = opts.getSessionId();
          if (id) {
            ptyInput(id, tail).catch(() => {});
            if (store.ui.broadcast) broadcastInput(id, tail);
            // 补上的部分自己也要进拼行器，否则下一次联想会以为还是半截
            tracker.feed(tail);
          }
          return false;
        }
      }
      return true;
    });

    term.onData((data) => {
      const id = opts.getSessionId();
      if (!id) return;
      ptyInput(id, data).catch(() => {});
      // 广播：同一串输入再发给其它已连接的会话（含粘贴与输入法上屏）
      if (store.ui.broadcast) broadcastInput(id, data);
      tracker.feed(data);
    });

    term.onResize(({ cols, rows }) => {
      const id = opts.getSessionId();
      if (!id) return;
      ptyResize(id, cols, rows).catch(() => {});
    });

    // 往上滚看历史时先收起建议；回到最新一行后再敲字会重新算一次
    term.onScroll(() => opts.onScroll?.());

    // 输出解析完（提示符落下来、行折行）都要重算一次，否则灰字会停在旧位置
    term.onWriteParsed(() => opts.onRender?.());

    ro = new ResizeObserver(() => {
      // 隐藏的标签页尺寸为 0，跳过以免把终端压成 1 列
      if (!opts.isActive()) return;
      refs.fit.value?.fit();
    });
    ro.observe(hostRef.value);

    refs.term.value = term;
    refs.fit.value = fit;
    refs.search.value = search;
  }

  /** 面板尺寸或字体变化后重算行列；调用方一般不需要自己 nextTick */
  async function refit() {
    await nextTick();
    refs.fit.value?.fit();
  }

  watch(
    () => store.ui.termTheme,
    () => {
      const term = refs.term.value;
      if (!term) return;
      term.options.theme = currentTheme.value;
      term.options.minimumContrastRatio = minContrast.value;
    }
  );

  // 字体/字号改动后要重算字符宽度，否则列数会错位
  watch(
    () => store.ui.termFont,
    async (f) => {
      const term = refs.term.value;
      if (!term) return;
      term.options.fontFamily = `"${f.family}",Consolas,ui-monospace,monospace`;
      term.options.fontSize = f.size;
      await refit();
    },
    { deep: true }
  );

  // SFTP 右键「插入路径到终端」：只有活动标签消费，消费完清空避免重复粘贴
  watch(
    () => store.ui.termInsertTick,
    () => {
      const text = store.ui.termInsert;
      if (!text || !opts.isActive()) return;
      if (!opts.getSessionId()) {
        opts.onError("终端尚未连接，无法插入路径");
        store.ui.termInsert = "";
        return;
      }
      refs.term.value?.paste(text);
      refs.term.value?.focus();
      store.ui.termInsert = "";
    }
  );

  // 弹窗关闭后把焦点还给终端：否则焦点留在 body 上，敲键盘既进不了终端也进不了输入框
  watch(
    () => store.ui.focusTick,
    () => {
      if (opts.isActive()) refs.term.value?.focus();
    }
  );

  onMounted(() => initTerm());

  onBeforeUnmount(() => {
    ro?.disconnect();
    refs.term.value?.dispose();
    refs.term.value = null;
    refs.fit.value = null;
    refs.search.value = null;
  });

  return { isDark, toggleTheme, initTerm, refit };
}
