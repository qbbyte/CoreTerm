/**
 * 终端字符集：会话级的「字节 → 文本」解码表。
 *
 * 为什么不自动探测：终端是持续流，没有文件头可嗅，前几个字节的猜测一旦出错
 * 就是整屏乱码，而且要回退已经来不及。所以默认 UTF-8，连老系统时手动切一次，
 * 选择跟着会话存进 `sessions.json`。
 */

import { makeDecoder } from "./bytes";

export const DEFAULT_ENCODING = "utf-8";

/**
 * 状态栏下拉里给的候选。
 *
 * 只列实际会遇到的几种：GBK / GB18030 是中文 Windows 与老国产系统，
 * Big5 是繁体环境，Shift_JIS / EUC-KR 是日韩；`windows-1252` 覆盖西文。
 * `iso-8859-1` 不单列 —— WHATWG 把它映射到 `windows-1252`，两个选项会重名。
 */
export const TERM_ENCODINGS: { id: string; label: string }[] = [
  { id: "utf-8", label: "UTF-8" },
  { id: "gbk", label: "GBK" },
  { id: "gb18030", label: "GB18030" },
  { id: "big5", label: "Big5" },
  { id: "shift_jis", label: "Shift_JIS" },
  { id: "euc-jp", label: "EUC-JP" },
  { id: "euc-kr", label: "EUC-KR" },
  { id: "windows-1252", label: "Latin-1" },
];

/**
 * 归一成 WHATWG 规范标签（小写）。
 *
 * 空值、乱码标签都退回 UTF-8：`sessions.json` 可能被人手改过，
 * 一个不认识的值不该让终端整屏挂掉。
 */
export function normalizeEncoding(encoding?: string | null): string {
  return makeDecoder(encoding || DEFAULT_ENCODING).encoding;
}

/** 展示用标签：候选里有的用写好的名字，其余按原值大写 */
export function encodingLabel(encoding?: string | null): string {
  const id = normalizeEncoding(encoding);
  return TERM_ENCODINGS.find((e) => e.id === id)?.label ?? id.toUpperCase();
}
