/**
 * 界面偏好：终端配色、字体字号、登录脚本。
 *
 * 全部即时写入 localStorage，没有「保存 / 取消」概念；面板只负责展示。
 */

import { syncDesktopPrefs } from "../api/desktop";
import { ptyInput } from "../api/ssh";
import { transferSetLimit } from "../api/sftp";
import type { Snippet, TermFont, TermTheme, UiTheme } from "../types";
import {
  writeAutoLog,
  writeAutoSuggest,
  writeCloseToTray,
  writeLoginClear,
  writeLoginScript,
  writeLogKeep,
  writeNotifyTransfers,
  writeSnippets,
  writeTermFont,
  writeTermTheme,
  writeTransferLimit,
  writeUiTheme,
  writeVerifyTransfers,
  writeOsBrand,
} from "./persist";
import { pruneSessionLogs } from "./sessionlog";
import { store } from "./state";

/** 传输完成后的 SHA-256 校验开关；对之后发起的传输生效 */
export function setVerifyTransfers(on: boolean): void {
  store.ui.verifyTransfers = on;
  writeVerifyTransfers(on);
}

/** 把当前桌面偏好同步给 Rust 侧；浏览器预览下静默忽略 */
export function syncDesktopPreferences(): void {
  void syncDesktopPrefs(store.ui.closeToTray, store.ui.notifyTransfers).catch(() => {});
}

/** 关闭主窗口是否最小化到托盘；改完立即通知后端，下一次点关闭马上生效 */
export function setCloseToTray(on: boolean): void {
  store.ui.closeToTray = on;
  writeCloseToTray(on);
  syncDesktopPreferences();
}

/** 传输完成 / 失败是否弹系统通知 */
export function setNotifyTransfers(on: boolean): void {
  store.ui.notifyTransfers = on;
  writeNotifyTransfers(on);
  syncDesktopPreferences();
}

/**
 * 让活动终端拿回键盘焦点。
 *
 * 弹窗里的输入框用过之后焦点留在 body 上，敲键盘既进不了终端也进不了输入框，
 * 用户会以为终端"死了"；关弹窗时调一次，恢复"打开就能打字"。
 */
export function focusActiveTerminal() {
  store.ui.focusTick++;
}

/**
 * 切到主机库并聚焦搜索框。
 *
 * 用一次性标记而不是计数器：主机库是被 `v-if` 挂载的，切过去时组件才刚创建，
 * 计数器在挂载那一刻已经加过了，监听器赶不上；标记在挂载后仍为 true，`immediate` 能接住。
 */
export function focusHostSearch() {
  store.ui.workView = "hosts";
  store.ui.hostSearchFocus = true;
}

/**
 * 聚焦搜索框（Ctrl+Shift+F）。
 *
 * 左列展开时搜的是左列那棵树（它就是给「切机器」用的，搜索框就在手边）；
 * 左列收起时才切到主机库 —— 那里是管理动作的地盘，不切过去就没有搜索框。
 * 用一次性标记而不是计数器，原因同 {@link focusHostSearch}。
 */
export function focusSessionSearch() {
  if (store.ui.treeOpen) {
    store.ui.treeSearchFocus = true;
    return;
  }
  focusHostSearch();
}

/** 把一段文本交给活动终端，粘贴到当前命令后面（不自动回车） */
export function insertToTerminal(text: string) {
  store.ui.termInsert = text;
  store.ui.termInsertTick++;
}

/** 常见等宽字体；本机没装的会由浏览器回退到下一个 */
export const FONT_CHOICES = [
  "Cascadia Mono",
  "Cascadia Code",
  "JetBrains Mono",
  "Maple Mono",
  "Consolas",
  "Fira Code",
  "Sarasa Mono SC",
];

/**
 * 宝塔风格：方括号包住、主机名橙色（256 色 208）、只显示当前目录名，
 * 与 BT-Panel 终端里 `[root@VM-0-4-centos ~]#` 的观感一致；`\$` 让普通用户显示 $。
 */
export const BT_PS1_SCRIPT = [
  "export PS1='[\\[\\e[38;5;208m\\]\\u@\\h\\[\\e[0m\\] \\W]\\$ '",
  "alias ls='ls --color=auto'",
  "alias ll='ls -alF --color=auto'",
].join("\n");

/** 服务器原生提示符（CentOS 默认样式），用于撤销自定义 PS1 */
export const DEFAULT_PS1_SCRIPT = "export PS1='[\\u@\\h \\W]\\$ '";

export function setTermFont(next: Partial<TermFont>) {
  store.ui.termFont = { ...store.ui.termFont, ...next };
  writeTermFont(store.ui.termFont);
}

/** 设置里色卡的展示顺序与配色：只用来画小方块，真实颜色在 tokens.css */
export const UI_THEMES: {
  id: UiTheme;
  label: string;
  /** 底色 / 描边 / 强调色，够画一个 14px 的小样 */
  bg: string;
  border: string;
  accent: string;
}[] = [
  { id: "light", label: "浅色", bg: "#f5f8fc", border: "#e3e8f0", accent: "#2f6bff" },
  { id: "solarized", label: "纸感", bg: "#fdf6e3", border: "#e5dcc4", accent: "#268bd2" },
  { id: "dark", label: "深色", bg: "#1b2028", border: "#2a323d", accent: "#5b8bff" },
  { id: "night", label: "夜色", bg: "#1a1b26", border: "#2a2e42", accent: "#7aa2f7" },
];

export function setTermTheme(mode: TermTheme) {
  store.ui.termTheme = mode;
  writeTermTheme(mode);
}

/**
 * 把界面主题写到 `<html data-theme>`：整套颜色都在 CSS 变量里，
 * 这里只翻一个属性，组件不需要知道当前是什么主题。
 */
export function applyUiTheme(mode: UiTheme) {
  document.documentElement.dataset.theme = mode;
}

export function setUiTheme(mode: UiTheme) {
  store.ui.uiTheme = mode;
  applyUiTheme(mode);
  writeUiTheme(mode);
}

export function setLoginScript(text: string) {
  store.ui.loginScript = text;
  writeLoginScript(text);
}

export function setLoginClear(on: boolean) {
  store.ui.loginScriptClear = on;
  writeLoginClear(on);
}

/** 命令联想开关：关掉之后 `handleLine` 直接不产生候选，终端行为回到原样 */
export function setOsIconBrand(on: boolean) {
  store.ui.osIconBrand = on;
  writeOsBrand(on);
}

export function setAutoSuggest(on: boolean) {
  store.ui.autoSuggest = on;
  writeAutoSuggest(on);
}

/**
 * 新会话默认是否自动记录终端输出。
 *
 * 只影响「没表过态」的会话：已经有 `autoLog` 的会话仍按自己的设置走，
 * 否则改一次默认值会把用户逐台配好的选择全冲掉。
 */
export function setAutoLogDefault(on: boolean) {
  store.ui.autoLogDefault = on;
  writeAutoLog(on);
}

/**
 * 会话日志最多保留几份（0 = 不限制）。
 *
 * 调小上限或打开限制时立刻按新上限清一次旧文件，不用等下一次连接；
 * 正在录制的文件后端会跳过，不会把正在写的日志删掉。
 * 返回本次实际删掉的份数。
 */
export async function setLogKeep(n: number): Promise<number> {
  const keep = Number.isInteger(n) && n >= 0 ? n : 0;
  store.ui.logKeep = keep;
  writeLogKeep(keep);
  return keep > 0 ? pruneSessionLogs(keep) : 0;
}

/**
 * 设置全局限速（字节/秒，0 = 不限速）。
 * 写偏好并立刻通知后端：正在跑的任务也会按新上限放慢。
 */
export async function setTransferLimit(bytesPerSec: number): Promise<void> {
  const n = Number.isFinite(bytesPerSec) && bytesPerSec > 0 ? Math.round(bytesPerSec) : 0;
  store.ui.transferLimit = n;
  writeTransferLimit(n);
  try {
    await transferSetLimit(n);
  } catch {
    // 浏览器预览没有 Tauri 后端，静默忽略
  }
}

/**
 * 把多行脚本压成一条可执行命令：
 * 逐行发送会让 shell 把每行都回显出来，屏幕上留一串命令；压成一行只回显一次，
 * 再配合「执行后清屏」就完全看不见。注释行必须剔除，否则 `; #` 会把后面的命令全注释掉。
 */
export function oneLineScript(script: string): string {
  return script
    .split(/\r?\n/)
    .map((l) => l.trim())
    .filter((l) => l && !l.startsWith("#"))
    .join("; ");
}

/** 把一段命令立刻送进当前活动会话（改模板后立刻能看到效果，不必重连） */
export async function pushToActiveSession(text: string) {
  const id = store.conn.sessionId;
  if (!id || !text) return false;
  try {
    await ptyInput(id, text + "\n");
    return true;
  } catch {
    return false;
  }
}

// ---------------------------------------------------------------- 快捷命令

/** 增改一条快捷命令；按 id 判断，空 id 视为新增 */
export function saveSnippet(snippet: Snippet) {
  const list = store.ui.snippets.slice();
  const i = list.findIndex((s) => s.id === snippet.id);
  if (i >= 0) list[i] = snippet;
  else list.push(snippet);
  store.ui.snippets = list;
  writeSnippets(list);
}

export function removeSnippet(id: string) {
  const list = store.ui.snippets.filter((s) => s.id !== id);
  store.ui.snippets = list;
  writeSnippets(list);
}

/** 点一条快捷命令：插到提示符后面，由用户自己回车 */
export function useSnippet(snippet: Snippet) {
  insertToTerminal(snippet.command);
  store.ui.snippetsOpen = false;
}
