/**
 * 服务器日志跟读：把远端 `tail -F` / `journalctl -f` 的输出收进内存。
 *
 * 为什么不在终端里直接敲 `tail -f`：终端一滚屏、一开新标签，日志就找不回来了；
 * `tail -f` 还占着一条交互通道，Ctrl+C 一按就断。这里单独开一条 exec 通道，
 * 输出按块推到前端，可以随时暂停滚动、过滤、导出，也切标签不会丢。
 *
 * 只保留最近 2000 行：一晚上动辄几十万行，全留着只会把 WebView 撑爆。
 */

import { listen } from "@tauri-apps/api/event";
import { reactive } from "vue";

import { logTailStart, logTailStop } from "../api/logtail";
import { pushLog } from "./eventlog";
import { store } from "./state";

export type LogTailMode = "file" | "journal" | "container";

/** 缓冲区上限，超了从头丢 */
const MAX_LINES = 2000;

/** 常见日志位置，只是快捷入口，仍允许手填任意绝对路径 */
export const PRESET_FILES = [
  "/var/log/messages",
  "/var/log/syslog",
  "/var/log/secure",
  "/var/log/auth.log",
  "/var/log/nginx/access.log",
  "/var/log/nginx/error.log",
];

interface LogDataPayload {
  id: string;
  target: string;
  text: string;
}

interface LogExitPayload {
  id: string;
  target: string;
  reason: string;
}

export const tailState = reactive({
  /** 跟读所属的会话；切标签时用来判断这条流还归不归当前面板 */
  sessionId: "",
  running: false,
  target: "",
  mode: "file" as LogTailMode,
  /** 首次拉多少行历史 */
  lines: 200,
  /** 已收到的行；末尾未闭合的残行在 `pending` 里等下一个块 */
  rows: [] as string[],
  pending: "",
  /** 最近一次启动失败的原因 */
  error: "",
  /** 跟读结束的原因（远端 EOF / 断开 / 手动停止） */
  exit: "",
  /** 只看匹配行，空串为不过滤 */
  filter: "",
  /** 自动滚到底：用户往上翻时自动关掉，回到底部再打开 */
  follow: true,
  loading: false,
});

/** 过滤后的行，`index` 是原始行号（导出和定位都按原始顺序） */
export function visibleRows() {
  const q = tailState.filter.trim().toLowerCase();
  if (!q) return tailState.rows.map((text, i) => ({ i, text }));
  return tailState.rows
    .map((text, i) => ({ i, text }))
    .filter((r) => r.text.toLowerCase().includes(q));
}

function trimRows() {
  if (tailState.rows.length > MAX_LINES) {
    tailState.rows.splice(0, tailState.rows.length - MAX_LINES);
  }
}

/** 把一块文本按行切开，残行留在 pending 里等下一块补齐 */
function appendText(text: string) {
  const buf = tailState.pending + text;
  const parts = buf.split("\n");
  tailState.pending = parts.pop() ?? "";
  // `tail` 的输出带 \r\n，行尾的 \r 不剥掉会让每行末尾多一个方块
  for (const line of parts) tailState.rows.push(line.replace(/\r$/, ""));
  trimRows();
  // 远端不换行的最后一行也要看得见
  if (tailState.pending && tailState.rows.length === 0) {
    tailState.rows.push(tailState.pending);
  }
}

let listening = false;

/** 全局订阅一次，App 挂载时调用。 */
export async function initLogTailEvents() {
  if (listening) return;
  listening = true;
  try {
    await listen<LogDataPayload>("log:data", (e) => {
      // 切到别的标签后旧流可能还在收尾，别把别人的日志混进来
      if (e.payload.id !== tailState.sessionId) return;
      appendText(e.payload.text);
    });
    await listen<LogExitPayload>("log:exit", (e) => {
      if (e.payload.id !== tailState.sessionId) return;
      // 手动停止时前端已经把 running 置 false，这里只补原因
      if (tailState.running) {
        tailState.running = false;
        tailState.exit = e.payload.reason;
        pushLog("warn", "日志", `跟读结束 · ${e.payload.reason}`);
      }
    });
  } catch {
    // 纯浏览器预览下没有 Tauri 事件系统
  }
}

/** 开始跟读。同一个会话换文件时 Rust 侧会先停旧任务。 */
export async function startTail(
  sessionId: string,
  target: string,
  mode: LogTailMode,
  lines: number
) {
  if (!sessionId) {
    tailState.error = "先连一台主机";
    return;
  }
  const t = target.trim();
  if (!t) {
    tailState.error =
      mode === "file" ? "填日志文件路径" : mode === "journal" ? "填 systemd 单元名" : "填容器名";
    return;
  }
  tailState.loading = true;
  tailState.error = "";
  tailState.exit = "";
  tailState.rows = [];
  tailState.pending = "";
  // 切到另一台主机跟读时，先把上一条流停掉，别让它挂在后台白跑
  if (tailState.running && tailState.sessionId && tailState.sessionId !== sessionId) {
    await logTailStop(tailState.sessionId).catch(() => {});
  }
  tailState.sessionId = sessionId;
  tailState.target = t;
  tailState.mode = mode;
  tailState.lines = lines;
  tailState.follow = true;
  try {
    await logTailStart(sessionId, t, mode, lines);
    tailState.running = true;
    pushLog("info", "日志", `开始跟读 ${t}`);
  } catch (e) {
    tailState.running = false;
    tailState.error = e instanceof Error ? e.message : String(e);
  } finally {
    tailState.loading = false;
  }
}

/** 停止跟读。没在跑的时候调用也安全。 */
export async function stopTail() {
  const id = tailState.sessionId;
  if (!id) return;
  tailState.running = false;
  tailState.exit = "已手动停止";
  try {
    await logTailStop(id);
  } catch (e) {
    tailState.error = e instanceof Error ? e.message : String(e);
  }
}

/** 会话断开时清场：任务随连接一起没了，前端不用再发停止命令。 */
export function resetTail() {
  tailState.running = false;
  tailState.target = "";
  tailState.rows = [];
  tailState.pending = "";
  tailState.exit = "";
  tailState.error = "";
  tailState.sessionId = "";
}

export function clearTail() {
  tailState.rows = [];
  tailState.pending = "";
}

/** 导出为 txt：过滤生效时只导可见的行。 */
export function exportTail() {
  const rows = visibleRows().map((r) => r.text);
  if (!rows.length) return;
  const blob = new Blob([rows.join("\n")], { type: "text/plain;charset=utf-8" });
  const url = URL.createObjectURL(blob);
  const base = tailState.target.split("/").filter(Boolean).pop() ?? "server-log";
  const a = document.createElement("a");
  a.href = url;
  a.download = `${base}-${Date.now()}.log`;
  a.click();
  URL.revokeObjectURL(url);
}

/** 打开工具面板并切到服务日志页，供状态栏/菜单复用。 */
export function openLogPanel() {
  store.ui.toolTab = "svclog";
  store.ui.toolOpen = true;
}

/**
 * 直接跟随某个容器的日志（`docker logs -f`）。
 *
 * 从容器页点「实时跟随」走这里：换页、开面板、起跟读三件事一次做完，
 * 用户不用先切页签再手填容器名 —— 名字填错一个字符就是空面板。
 */
export async function tailContainerLogs(sessionId: string, container: string, lines = 200) {
  openLogPanel();
  await startTail(sessionId, container, "container", lines);
}
