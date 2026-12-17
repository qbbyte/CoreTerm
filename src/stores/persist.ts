/**
 * 本地持久化的读取逻辑（主题、字体、登录脚本）。
 *
 * 单独成文件是为了不让 `stores/index.ts` 与 `stores/ui.ts` 互相 import：
 * 两边都只依赖这里，方向单一。
 */

import type { Snippet, TermFont, TermTheme, TransferTask, UiTheme } from "../types";
import type { SftpSortDir, SftpSortKey } from "../utils/sftp";

const KEY_FONT = "coreterm.termFont";
const KEY_THEME = "coreterm.termTheme";
const KEY_UI = "coreterm.uiTheme";
const KEY_SCRIPT = "coreterm.loginScript";
const KEY_CLEAR = "coreterm.loginScriptClear";
const KEY_SUGGEST = "coreterm.autoSuggest";
const KEY_OS_BRAND = "coreterm.osIconBrand";
const KEY_AUTO_LOG = "coreterm.autoLog";
const KEY_LOG_KEEP = "coreterm.logKeep";
const KEY_SFTP_SORT = "coreterm.sftpSort";
const KEY_CLOSE_TO_TRAY = "coreterm.closeToTray";
const KEY_NOTIFY_TRANSFERS = "coreterm.notifyTransfers";
const KEY_VERIFY_TRANSFERS = "coreterm.verifyTransfers";
const KEY_BROADCAST_TARGETS = "coreterm.broadcastTargets";

/** 上次广播勾选的目标标签（会话键，不含后端临时 sessionId） */
export function readBroadcastTargets(): string[] {
  try {
    const raw = localStorage.getItem(KEY_BROADCAST_TARGETS);
    if (!raw) return [];
    const parsed: unknown = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    return parsed.filter((v): v is string => typeof v === "string" && v !== "");
  } catch {
    return [];
  }
}

export function writeBroadcastTargets(keys: string[]) {
  try {
    localStorage.setItem(KEY_BROADCAST_TARGETS, JSON.stringify(keys));
  } catch {
    // 忽略
  }
}

/** 传输完成后是否回读两侧做 SHA-256 校验；默认关（大文件会多读一遍） */
export function readVerifyTransfers(): boolean {
  try {
    return localStorage.getItem(KEY_VERIFY_TRANSFERS) === "1";
  } catch {
    return false;
  }
}

export function writeVerifyTransfers(on: boolean) {
  try {
    localStorage.setItem(KEY_VERIFY_TRANSFERS, on ? "1" : "0");
  } catch {
    // 忽略
  }
}

/** 关闭主窗口时最小化到托盘；默认关，保持与旧版一致的关闭即退出 */
export function readCloseToTray(): boolean {
  try {
    return localStorage.getItem(KEY_CLOSE_TO_TRAY) === "1";
  } catch {
    return false;
  }
}

export function writeCloseToTray(on: boolean) {
  try {
    localStorage.setItem(KEY_CLOSE_TO_TRAY, on ? "1" : "0");
  } catch {
    // 忽略
  }
}

/** 传输完成 / 失败时是否发系统通知；默认开 */
export function readNotifyTransfers(): boolean {
  try {
    return localStorage.getItem(KEY_NOTIFY_TRANSFERS) !== "0";
  } catch {
    return true;
  }
}

export function writeNotifyTransfers(on: boolean) {
  try {
    localStorage.setItem(KEY_NOTIFY_TRANSFERS, on ? "1" : "0");
  } catch {
    // 忽略
  }
}

/** SFTP 文件列表排序偏好；没有存过或脏数据时回到名称升序 */
export function readSftpSort(): { key: SftpSortKey; dir: SftpSortDir } {
  try {
    const raw = localStorage.getItem(KEY_SFTP_SORT);
    if (raw) {
      const parsed = JSON.parse(raw) as Partial<{ key: SftpSortKey; dir: SftpSortDir }>;
      const key = parsed.key;
      const dir = parsed.dir;
      if (
        (key === "name" || key === "size" || key === "mtime") &&
        (dir === "asc" || dir === "desc")
      ) {
        return { key, dir };
      }
    }
  } catch {
    // 解析失败用默认值
  }
  return { key: "name", dir: "asc" };
}

export function writeSftpSort(sort: { key: SftpSortKey; dir: SftpSortDir }) {
  try {
    localStorage.setItem(KEY_SFTP_SORT, JSON.stringify(sort));
  } catch {
    // 忽略
  }
}

// ---------------------------------------------------------------- 文件传输

const KEY_TRANSFER_LIMIT = "coreterm.transferLimit";
const KEY_TRANSFERS = "coreterm.transfers";
/** 持久化队列最多留最近 100 条，避免长期使用把 localStorage 撑爆 */
export const TRANSFER_HISTORY_LIMIT = 100;

/** 全局限速（字节/秒），0 = 不限速 */
export function readTransferLimit(): number {
  try {
    const raw = localStorage.getItem(KEY_TRANSFER_LIMIT);
    const n = raw === null ? 0 : Number(raw);
    if (Number.isFinite(n) && n > 0) return Math.round(n);
  } catch {
    // 忽略
  }
  return 0;
}

export function writeTransferLimit(bytesPerSec: number) {
  try {
    localStorage.setItem(KEY_TRANSFER_LIMIT, String(bytesPerSec));
  } catch {
    // 忽略
  }
}

/**
 * 读取上次退出时保存的传输队列。
 *
 * 启动时后端没有任何任务在跑，所以 running / paused 一律视为「已中断」，
 * 保留原始路径与会话信息，等用户重新连上对应会话后点继续。
 * 逐条校验类型：localStorage 用户可改，坏条目直接丢弃。
 */
export function readTransfers(): TransferTask[] {
  try {
    const raw = localStorage.getItem(KEY_TRANSFERS);
    if (!raw) return [];
    const parsed: unknown = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    const out: TransferTask[] = [];
    for (const item of parsed) {
      if (typeof item !== "object" || item === null) continue;
      const t = item as Partial<TransferTask>;
      if (typeof t.id !== "string" || !t.id) continue;
      if (t.dir !== "up" && t.dir !== "down") continue;
      if (typeof t.name !== "string" || typeof t.target !== "string") continue;
      const status = t.status;
      if (
        status !== "running" &&
        status !== "paused" &&
        status !== "done" &&
        status !== "failed" &&
        status !== "cancelled" &&
        status !== "interrupted"
      ) {
        continue;
      }
      const num = (v: unknown, fallback: number) =>
        typeof v === "number" && Number.isFinite(v) && v >= 0 ? v : fallback;
      const failedFiles = Array.isArray(t.failedFiles)
        ? t.failedFiles
            .filter(
              (f) =>
                !!f &&
                typeof f.name === "string" &&
                typeof f.error === "string" &&
                typeof f.source === "string" &&
                typeof f.targetDir === "string"
            )
            .map((f) => ({
              name: f.name,
              error: f.error,
              source: f.source,
              targetDir: f.targetDir,
            }))
        : [];
      out.push({
        id: t.id,
        name: t.name,
        dir: t.dir,
        target: t.target,
        size: num(t.size, 0),
        transferred: num(t.transferred, 0),
        files: num(t.files, 1),
        doneFiles: num(t.doneFiles, 0),
        speed: 0,
        status: status === "running" || status === "paused" ? "interrupted" : status,
        error: typeof t.error === "string" ? t.error : undefined,
        limit: num(t.limit, 0),
        failedFiles: failedFiles.length ? failedFiles : undefined,
        sessionId: typeof t.sessionId === "string" ? t.sessionId : "",
        sessionName: typeof t.sessionName === "string" ? t.sessionName : "",
        source: typeof t.source === "string" ? t.source : "",
        createdAt: num(t.createdAt, 0),
      });
      if (out.length >= TRANSFER_HISTORY_LIMIT) break;
    }
    return out;
  } catch {
    return [];
  }
}

/** 落盘当前队列（不含瞬时速度）；写入失败静默忽略 */
export function writeTransfers(list: TransferTask[]) {
  try {
    const slim = list.slice(0, TRANSFER_HISTORY_LIMIT).map((t) => ({ ...t, speed: 0 }));
    localStorage.setItem(KEY_TRANSFERS, JSON.stringify(slim));
  } catch {
    // 忽略
  }
}

/**
 * 旧版「冒号风格」模板（`\u@\h:` + 绿色）已下线：命中这条特征就当作空脚本，
 * 让老用户回到服务器原生提示符，而不是继续背着一个我们不再提供的样式。
 */
const LEGACY_COLON_PS1 = "export PS1='\\[\\e[32m\\]\\u@\\h";

export function readTermFont(): TermFont {
  try {
    const raw = localStorage.getItem(KEY_FONT);
    if (raw) {
      const parsed = JSON.parse(raw) as Partial<TermFont>;
      return {
        family: typeof parsed.family === "string" ? parsed.family : "Cascadia Mono",
        size: typeof parsed.size === "number" ? parsed.size : 13.5,
      };
    }
  } catch {
    // 解析失败用默认值
  }
  return { family: "Cascadia Mono", size: 13.5 };
}

export function writeTermFont(font: TermFont) {
  try {
    localStorage.setItem(KEY_FONT, JSON.stringify(font));
  } catch {
    // 隐私模式或非浏览器环境，忽略
  }
}

export function readTermTheme(): TermTheme {
  try {
    const v = localStorage.getItem(KEY_THEME);
    if (v === "light" || v === "dark") return v;
  } catch {
    // 忽略
  }
  return "dark";
}

export function writeTermTheme(mode: TermTheme) {
  try {
    localStorage.setItem(KEY_THEME, mode);
  } catch {
    // 忽略
  }
}

/** 界面主题：默认浅色；老版本只存过 light / dark，这两值正好也是现在的 id */
const UI_THEME_IDS: UiTheme[] = ["light", "solarized", "dark", "night"];

export function readUiTheme(): UiTheme {
  try {
    const v = localStorage.getItem(KEY_UI) as UiTheme | null;
    if (v && UI_THEME_IDS.includes(v)) return v;
  } catch {
    // 忽略
  }
  return "light";
}

export function writeUiTheme(mode: UiTheme) {
  try {
    localStorage.setItem(KEY_UI, mode);
  } catch {
    // 忽略
  }
}

export function readLoginScript(): string {
  try {
    const v = localStorage.getItem(KEY_SCRIPT) ?? "";
    if (v.trimStart().startsWith(LEGACY_COLON_PS1)) {
      localStorage.removeItem(KEY_SCRIPT);
      return "";
    }
    return v;
  } catch {
    return "";
  }
}

export function writeLoginScript(text: string) {
  try {
    localStorage.setItem(KEY_SCRIPT, text);
  } catch {
    // 忽略
  }
}

export function readLoginClear(): boolean {
  try {
    return localStorage.getItem(KEY_CLEAR) !== "0";
  } catch {
    return true;
  }
}

export function writeLoginClear(on: boolean) {
  try {
    localStorage.setItem(KEY_CLEAR, on ? "1" : "0");
  } catch {
    // 忽略
  }
}

/** 命令联想：默认开，只有显式存了 "0" 才关 */
export function readAutoSuggest(): boolean {
  try {
    return localStorage.getItem(KEY_SUGGEST) !== "0";
  } catch {
    return true;
  }
}

export function writeAutoSuggest(on: boolean) {
  try {
    localStorage.setItem(KEY_SUGGEST, on ? "1" : "0");
  } catch {
    // 忽略
  }
}

/**
 * 主机列表的系统图标是否用品牌色（Ubuntu 橙、Debian 红…）。
 * 默认开：图标认得出来是第一目标；想要更素的可以关掉，退回分组色。
 */
export function readOsBrand(): boolean {
  try {
    return localStorage.getItem(KEY_OS_BRAND) !== "0";
  } catch {
    return true;
  }
}

export function writeOsBrand(on: boolean) {
  try {
    localStorage.setItem(KEY_OS_BRAND, on ? "1" : "0");
  } catch {
    // 忽略
  }
}

/**
 * 新会话是否默认自动记录终端输出。
 * 默认关：日志会一直写盘，不该在用户没同意的情况下悄悄产生文件。
 */
export function readAutoLog(): boolean {
  try {
    return localStorage.getItem(KEY_AUTO_LOG) === "1";
  } catch {
    return false;
  }
}

export function writeAutoLog(on: boolean) {
  try {
    localStorage.setItem(KEY_AUTO_LOG, on ? "1" : "0");
  } catch {
    // 忽略
  }
}

/**
 * 会话日志最多保留几份。0 表示不限制（默认，与旧版行为一致）；
 * 脏数据（负数、小数、非数字）一律回落到 0。
 */
export function readLogKeep(): number {
  try {
    const raw = localStorage.getItem(KEY_LOG_KEEP);
    if (raw === null) return 0;
    const n = Number(raw);
    return Number.isInteger(n) && n >= 0 ? n : 0;
  } catch {
    return 0;
  }
}

export function writeLogKeep(n: number) {
  try {
    localStorage.setItem(KEY_LOG_KEEP, String(n));
  } catch {
    // 忽略
  }
}

// ---------------------------------------------------------------- 分组

const KEY_EMPTY_GROUPS = "coreterm.emptyGroups";
const KEY_GROUP_ORDER = "coreterm.groupOrder";

/**
 * 没有主机的空目录路径。
 *
 * 分组本身不单独存表，是从会话的 `group` 字段现算的；只有「先建目录、还没放机器」
 * 这种状态在会话里没有落点，才需要单独记一份。目录里有了主机也不会删记录 ——
 * 树是按并集算的，重复不会长出第二个节点，删主机时目录仍留着。
 */
export function readEmptyGroups(): string[] {
  try {
    const raw = localStorage.getItem(KEY_EMPTY_GROUPS);
    if (!raw) return [];
    const parsed: unknown = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    return parsed.filter((v): v is string => typeof v === "string" && v.trim() !== "");
  } catch {
    return [];
  }
}

export function writeEmptyGroups(list: string[]) {
  try {
    localStorage.setItem(KEY_EMPTY_GROUPS, JSON.stringify(list));
  } catch {
    // 忽略
  }
}

/**
 * 同级目录的手动顺序：key 是父路径（根级为 `""`），值是该层子目录名的顺序。
 * 没列到的名字仍按拼音排，排在手工排过的后面。
 */
export function readGroupOrder(): Record<string, string[]> {
  try {
    const raw = localStorage.getItem(KEY_GROUP_ORDER);
    if (!raw) return {};
    const parsed: unknown = JSON.parse(raw);
    if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) return {};
    const out: Record<string, string[]> = {};
    for (const [k, v] of Object.entries(parsed as Record<string, unknown>)) {
      if (!Array.isArray(v)) continue;
      out[k] = v.filter((s): s is string => typeof s === "string");
    }
    return out;
  } catch {
    return {};
  }
}

export function writeGroupOrder(order: Record<string, string[]>) {
  try {
    localStorage.setItem(KEY_GROUP_ORDER, JSON.stringify(order));
  } catch {
    // 忽略
  }
}

const KEY_COLLAPSED = "coreterm.collapsedGroups";

/** 两个界面各存一份：左列那棵树与主机库的表格是两种用途，共用一个集合会互相打扰 */
export interface CollapsedGroups {
  /** 主机库分组表格里收起的路径 */
  board: string[];
  /** 左列窄树里收起的路径（`__recent__` 这个伪分组也算） */
  tree: string[];
}

function cleanPaths(list: unknown): string[] {
  if (!Array.isArray(list)) return [];
  const out = new Set<string>();
  for (const v of list) {
    if (typeof v === "string" && v !== "") out.add(v);
  }
  return [...out];
}

/**
 * 收起的目录路径。
 *
 * 这里只存路径不存层级：分组本来就是个 `/` 分隔的字符串，路径没了自然对不上；
 * 已删除的目录由调用方在写回前用当前树剪掉（见 useCollapsedGroups 的 prune），
 * 免得一份 localStorage 越滚越长。
 */
export function readCollapsedGroups(): CollapsedGroups {
  try {
    const raw = localStorage.getItem(KEY_COLLAPSED);
    if (!raw) return { board: [], tree: [] };
    const parsed: unknown = JSON.parse(raw);
    if (typeof parsed !== "object" || parsed === null) return { board: [], tree: [] };
    const o = parsed as Record<string, unknown>;
    return { board: cleanPaths(o.board), tree: cleanPaths(o.tree) };
  } catch {
    return { board: [], tree: [] };
  }
}

export function writeCollapsedGroups(v: CollapsedGroups) {
  try {
    localStorage.setItem(KEY_COLLAPSED, JSON.stringify({ board: v.board, tree: v.tree }));
  } catch {
    // 忽略
  }
}

// ---------------------------------------------------------------- 事件日志

const KEY_LOGS = "coreterm.logs";
/** 与 `eventlog.MAX` 同一个数：落盘时再兜一次，防止手改过的存档撑爆 */
export const LOG_LIMIT = 300;

/**
 * 事件日志的落盘格式。字段自己声明一遍而不是从 `stores/eventlog` 借类型 ——
 * 那边要 import 本文件，反过来 import 就成了循环依赖。
 */
export interface PersistedLog {
  id: number;
  at: number;
  level: "info" | "warn" | "error";
  scope: string;
  text: string;
}

/**
 * 读事件日志。localStorage 是用户可编辑的，逐条校验类型，
 * 坏掉的行丢掉而不是让整个日志面板打不开。
 */
export function readLogs(): PersistedLog[] {
  try {
    const raw = localStorage.getItem(KEY_LOGS);
    if (!raw) return [];
    const parsed: unknown = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    const rows = parsed.flatMap((item): PersistedLog[] => {
      if (typeof item !== "object" || item === null) return [];
      const e = item as Partial<PersistedLog>;
      if (typeof e.at !== "number" || typeof e.text !== "string") return [];
      if (e.level !== "info" && e.level !== "warn" && e.level !== "error") return [];
      return [
        {
          id: typeof e.id === "number" ? e.id : 0,
          at: e.at,
          level: e.level,
          scope: typeof e.scope === "string" ? e.scope : "",
          text: e.text,
        },
      ];
    });
    return rows.slice(-LOG_LIMIT);
  } catch {
    return [];
  }
}

export function writeLogs(list: PersistedLog[]) {
  try {
    localStorage.setItem(KEY_LOGS, JSON.stringify(list.slice(-LOG_LIMIT)));
  } catch {
    // 配额满或被禁用：日志是旁路信息，写不进去不该影响主流程
  }
}

// ---------------------------------------------------------------- 最近连接

const KEY_RECENT = "coreterm.recent";
/** 最近连接最多记这么多台：再多也没人会从主机库里往下翻 */
export const RECENT_LIMIT = 12;

/**
 * 最近连接过的会话 id，按时间倒序。
 *
 * 只存 id 不存主机信息：会话改名、改地址后列表仍是最新的，删掉的会话在
 * `loadSessions()` 之后会被过滤掉，不会留下一条点不开的记录。
 */
export function readRecent(): string[] {
  try {
    const raw = localStorage.getItem(KEY_RECENT);
    if (!raw) return [];
    const parsed: unknown = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    return parsed
      .filter((v): v is string => typeof v === "string" && v !== "")
      .slice(0, RECENT_LIMIT);
  } catch {
    return [];
  }
}

export function writeRecent(list: string[]) {
  try {
    localStorage.setItem(KEY_RECENT, JSON.stringify(list.slice(0, RECENT_LIMIT)));
  } catch {
    // 忽略
  }
}

// ---------------------------------------------------------------- 工作区

const KEY_WORKSPACE = "coreterm.workspace";

/** 被恢复的一个标签：SSH 按会话 id 找回配置，本地终端连 shell 一起记下来 */
export interface WorkspaceTab {
  id: string;
  kind: "ssh" | "local";
  /** 本地终端的 shell 标识（`pwsh` / `wsl:Ubuntu` …） */
  shell?: string;
  /** 本地终端的显示名：内存会话重启后没人给它起名了 */
  name?: string;
}

/** 上次退出时的工作区。标签内容（输出、滚动位置）不在这里，只存布局。 */
export interface WorkspaceState {
  tabs: WorkspaceTab[];
  activeTab: string;
  splits: Record<string, "row" | "col">;
  workView: "terminal" | "hosts" | "batch";
}

/**
 * 读工作区。localStorage 用户可改，逐项校验：
 * 一条脏数据不该让应用启动时打不开任何标签。
 */
export function readWorkspace(): WorkspaceState | null {
  try {
    const raw = localStorage.getItem(KEY_WORKSPACE);
    if (!raw) return null;
    const parsed: unknown = JSON.parse(raw);
    if (typeof parsed !== "object" || parsed === null) return null;
    const w = parsed as Partial<WorkspaceState>;
    const tabs = Array.isArray(w.tabs)
      ? w.tabs.flatMap((item): WorkspaceTab[] => {
          if (typeof item !== "object" || item === null) return [];
          const t = item as Partial<WorkspaceTab>;
          if (typeof t.id !== "string" || !t.id) return [];
          if (t.kind !== "ssh" && t.kind !== "local") return [];
          return [
            {
              id: t.id,
              kind: t.kind,
              shell: typeof t.shell === "string" ? t.shell : "",
              name: typeof t.name === "string" ? t.name : "",
            },
          ];
        })
      : [];
    const splits: Record<string, "row" | "col"> = {};
    if (typeof w.splits === "object" && w.splits !== null) {
      for (const [k, v] of Object.entries(w.splits as Record<string, unknown>)) {
        if (v === "row" || v === "col") splits[k] = v;
      }
    }
    const view = w.workView;
    return {
      tabs,
      activeTab: typeof w.activeTab === "string" ? w.activeTab : "",
      splits,
      workView: view === "hosts" || view === "batch" ? view : "terminal",
    };
  } catch {
    return null;
  }
}

export function writeWorkspace(ws: WorkspaceState) {
  try {
    localStorage.setItem(KEY_WORKSPACE, JSON.stringify(ws));
  } catch {
    // 忽略：工作区是便利功能，存不下也不该影响使用
  }
}

// ---------------------------------------------------------------- 快捷命令

const KEY_SNIPPETS = "coreterm.snippets";

/**
 * 读快捷命令。逐条校验字段类型 —— localStorage 是用户可编辑的，
 * 一条脏数据不该让整个面板打不开。
 */
export function readSnippets(): Snippet[] {
  try {
    const raw = localStorage.getItem(KEY_SNIPPETS);
    if (!raw) return [];
    const parsed: unknown = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    return parsed.flatMap((item): Snippet[] => {
      if (typeof item !== "object" || item === null) return [];
      const { id, name, command } = item as Partial<Snippet>;
      if (typeof id !== "string" || typeof command !== "string") return [];
      return [{ id, name: typeof name === "string" && name ? name : command, command }];
    });
  } catch {
    return [];
  }
}

export function writeSnippets(list: Snippet[]) {
  try {
    localStorage.setItem(KEY_SNIPPETS, JSON.stringify(list));
  } catch {
    // 忽略
  }
}

// ---------------------------------------------------------------- 工作集

const KEY_WORKSETS = "coreterm.worksets";
/** 一个工作集最多收多少台：再多一次开一堆标签，机器也扛不住 */
export const WORKSET_MAX = 40;

export interface Workset {
  id: string;
  name: string;
  /** 会话 id（`SessionMeta.id`），不是主机地址：同一台机器可以存成多条会话 */
  sessionIds: string[];
}

/**
 * 读工作集。逐条校验字段 —— 这个 key 也在 localStorage 里，用户能手改。
 * 空 id / 空名字 / 空成员一律丢：它们只会让列表里出现点不动的行。
 */
export function readWorksets(): Workset[] {
  try {
    const raw = localStorage.getItem(KEY_WORKSETS);
    if (!raw) return [];
    const parsed: unknown = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    return parsed.flatMap((item): Workset[] => {
      if (typeof item !== "object" || item === null) return [];
      const { id, name, sessionIds } = item as Partial<Workset>;
      if (typeof id !== "string" || !id || typeof name !== "string" || !name) return [];
      if (!Array.isArray(sessionIds)) return [];
      const ids = sessionIds.filter((v): v is string => typeof v === "string" && v !== "");
      if (!ids.length) return [];
      return [{ id, name, sessionIds: [...new Set(ids)].slice(0, WORKSET_MAX) }];
    });
  } catch {
    return [];
  }
}

export function writeWorksets(list: Workset[]) {
  try {
    localStorage.setItem(KEY_WORKSETS, JSON.stringify(list));
  } catch {
    // 忽略
  }
}

// ---------------------------------------------------------------- 命令历史
const KEY_HISTORY = "coreterm.cmdHistory";
/** 只留最近这么多条；再多既占地方也没人往下翻 */
export const HISTORY_LIMIT = 200;

/**
 * 读命令历史。和快捷命令一样逐条校验 —— 这个 key 用户也能手改。
 */
export function readHistory(): string[] {
  try {
    const raw = localStorage.getItem(KEY_HISTORY);
    if (!raw) return [];
    const parsed: unknown = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    return parsed
      .filter((v): v is string => typeof v === "string" && v.trim() !== "")
      .slice(0, HISTORY_LIMIT);
  } catch {
    return [];
  }
}

export function writeHistory(list: string[]) {
  try {
    localStorage.setItem(KEY_HISTORY, JSON.stringify(list.slice(0, HISTORY_LIMIT)));
  } catch {
    // 忽略
  }
}

// ---------------------------------------------------------------- 转发收藏

const KEY_FORWARD_BOOKMARKS = "coreterm.forwardBookmarks";

/**
 * 全局转发书签。与「存到会话」的区别：它不属于任何一台主机，
 * 勾了「连上就开」之后，任何连接建立时都会尝试开一次。
 */
export interface ForwardBookmark {
  kind: "local" | "dynamic" | "remote";
  bindHost: string;
  bindPort: number;
  destHost: string;
  destPort: number;
  /** 连接建立后自动开启 */
  auto: boolean;
}

export function readForwardBookmarks(): ForwardBookmark[] {
  try {
    const raw = localStorage.getItem(KEY_FORWARD_BOOKMARKS);
    if (!raw) return [];
    const parsed: unknown = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    return parsed.flatMap((item): ForwardBookmark[] => {
      if (typeof item !== "object" || item === null) return [];
      const b = item as Partial<ForwardBookmark>;
      const kind = b.kind;
      if (kind !== "local" && kind !== "dynamic" && kind !== "remote") return [];
      if (typeof b.bindPort !== "number") return [];
      return [
        {
          kind,
          bindHost: typeof b.bindHost === "string" && b.bindHost ? b.bindHost : "127.0.0.1",
          bindPort: b.bindPort,
          destHost: typeof b.destHost === "string" ? b.destHost : "",
          destPort: typeof b.destPort === "number" ? b.destPort : 0,
          auto: b.auto === true,
        },
      ];
    });
  } catch {
    return [];
  }
}

export function writeForwardBookmarks(list: ForwardBookmark[]) {
  try {
    localStorage.setItem(KEY_FORWARD_BOOKMARKS, JSON.stringify(list));
  } catch {
    // 忽略
  }
}
