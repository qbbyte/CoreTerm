/**
 * 命令历史：只记「我在终端里敲过什么」，不记远端回显、不记输出。
 *
 * 记录靠 `useTerminalInstance` 里的按键流拼行：xterm 只给 onData（用户输入），
 * 拿不到"当前行文本"，所以要自己维护一个缓冲。难点在于用户可能按方向键召回
 * 历史、用 Ctrl+W 删词、粘贴多行 —— 遇到这类按键就没法还原真实命令，宁可
 * 整行不记，也不记一条错的回去把下次补全带偏。
 */

import { dictSuggestions } from "./cmdDict";
import { HISTORY_LIMIT, writeHistory } from "./persist";
import { store } from "./state";

/** 单条命令的长度上限：再长的多半是粘贴的脚本，塞进历史只会把列表撑爆 */
const MAX_LEN = 1000;

/**
 * 明确不记的几条：清空历史本身，以及会带出密码的交互。
 * 这只是兜底 —— 真正稳妥的做法仍然是"敏感命令前面加一个空格"（与 shell 的
 * HISTCONTROL=ignorespace 一个习惯），这一条下面也照做了。
 */
const SKIP = /^(history\s+-c|history\s+-w|clear|exit|logout)$/;

/** 这条命令该不该进历史 */
function acceptable(cmd: string) {
  if (!cmd || cmd.length > MAX_LEN) return false;
  // 行首空格 = 主动不记录
  if (cmd.startsWith(" ")) return false;
  return !SKIP.test(cmd);
}

export function recordCommand(cmd: string) {
  const text = cmd.trim();
  if (!acceptable(cmd) || !text) return;
  const list = store.ui.cmdHistory.filter((c) => c !== text);
  list.unshift(text);
  store.ui.cmdHistory = list.slice(0, HISTORY_LIMIT);
  writeHistory(store.ui.cmdHistory);
}

export function removeHistory(cmd: string) {
  store.ui.cmdHistory = store.ui.cmdHistory.filter((c) => c !== cmd);
  writeHistory(store.ui.cmdHistory);
}

export function clearHistory() {
  store.ui.cmdHistory = [];
  writeHistory([]);
}

/** 联想的候选长度上限：太长的历史多数是粘贴的脚本，补出来会盖住半屏 */
const MAX_SUGGEST = 120;

/** 同时保留几个候选：Ctrl+→ 在它们之间轮换，再多也记不住 */
const MAX_CANDIDATES = 5;

/** 纯命令名（没有任何参数），比如 `docker`、`ls` 这种单独一条 */
function isBare(cmd: string) {
  return !cmd.trim().includes(" ");
}

/**
 * 从历史里挑出所有「以 line 开头且更长」的命令，按显示优先级排好。
 *
 * 几条保守规则，都是为了让联想只在"确定用户还在敲命令名"时出现：
 * - 行首空格 = 用户不想被记住这条，也就不该被联想
 * - 只敲了 1 个字符不猜，噪音远大于收益
 * - 行尾已经是空格，说明在敲参数，这时候补全命令名只会添乱
 *
 * 排序：带参数的命令排在纯命令名前面。历史里同时有 `docker` 和
 * `docker ps -a` 时，只补一个 `cker` 毫无信息量，先把整条命令端上来；
 * 其余保持"最近用过的在前"。
 */
export function matchSuggestions(history: readonly string[], line: string): string[] {
  if (line.length < 2) return [];
  if (line !== line.trimStart()) return [];
  if (line.endsWith(" ")) return [];

  const hits: string[] = [];
  for (const c of history) {
    if (c.length <= line.length || !c.startsWith(line)) continue;
    if (c.slice(line.length).length > MAX_SUGGEST) continue;
    if (hits.includes(c)) continue;
    hits.push(c);
    if (hits.length >= MAX_CANDIDATES * 3) break;
  }
  // sort 是稳定的，同组内仍是"最近在前"
  return hits.sort((a, b) => Number(isBare(a)) - Number(isBare(b))).slice(0, MAX_CANDIDATES);
}

/** 首选候选要补的尾巴（兼容旧调用点） */
export function bestSuggestion(history: readonly string[], line: string): string {
  const first = mergeCandidates(history, line)[0];
  return first ? first.slice(line.length) : "";
}

/**
 * 联想候选 = 历史命中 + 内置词典命中。
 *
 * 历史排在前面：那是你真敲过的，比词典更贴手；词典只负责"没跑过也能补"。
 * 两条来源都可能给同一个结果，去重后取前 5 条。
 */
export function mergeCandidates(history: readonly string[], line: string): string[] {
  const out = matchSuggestions(history, line);
  for (const d of dictSuggestions(line)) {
    if (out.length >= MAX_CANDIDATES) break;
    if (!out.includes(d)) out.push(d);
  }
  return out;
}

/**
 * 按键流拼行器。一个终端实例持有一个。
 *
 * - `\r` 提交；`\x7f` 退格；`\x03`（Ctrl+C）/ `\x15`（Ctrl+U）作废当前行
 * - 出现 ESC 序列（方向键、Home/End、Fx）或其他控制键 → 这一行不可信，丢弃
 * - 处理不了就整行放弃，绝不猜
 */
export function createLineTracker(
  onCommit: (cmd: string) => void,
  /** 每次按键后回报当前行：`dirty` 为真表示这一行不可信（方向键、Tab 等） */
  onLine?: (line: string, dirty: boolean) => void
) {
  let buf = "";
  let dirty = false;

  function reset() {
    buf = "";
    dirty = false;
  }

  function feed(data: string) {
    for (const ch of data) {
      const code = ch.codePointAt(0) ?? 0;
      if (ch === "\r") {
        if (!dirty && buf.trim()) onCommit(buf);
        reset();
        continue;
      }
      // 粘贴里的 \n：终端自己会当成回车，这里也跟着提交
      if (ch === "\n") continue;
      if (ch === "\x7f" || ch === "\b") {
        buf = buf.slice(0, -1);
        continue;
      }
      if (ch === "\x03" || ch === "\x15") {
        reset();
        continue;
      }
      if (ch === "\x1b") {
        // 方向键、功能键都从 ESC 起头；一旦出现就放弃这一行
        dirty = true;
        continue;
      }
      if (code < 0x20) {
        // Ctrl+W / Ctrl+A / Tab 补全等：无法还原真实命令
        dirty = true;
        continue;
      }
      if (!dirty) buf += ch;
    }
    // 没按回车的半行不落盘：下次按键会继续拼，回车时才提交
    onLine?.(buf, dirty);
  }

  return { feed, reset };
}
