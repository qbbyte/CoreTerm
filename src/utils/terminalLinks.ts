/**
 * 终端输出里「可以点一下」的东西：远端绝对路径、`ssh` 命令。
 *
 * 只做两件低风险的事，宁可少认也不错认：
 *
 * - **绝对路径**：`/var/log/nginx/error.log`、`/etc/nginx/nginx.conf:42`。
 *   要求是以 `/` 开头的完整路径，且左边不是字母数字、`:`、`/`、`=`、`@`
 *   —— 不然会把 `https://a.com/b/c` 的 `/b/c`、`a/b/c` 这种相对路径也认进来。
 * - **ssh 命令**：`ssh root@10.0.0.9`、`ssh -p 2222 ops@bastion`。
 *   裸的 `user@host` 刻意不认：它和邮箱地址长得一模一样，认错就会把
 *   `zhang@example.com` 当成一台机器去连。
 *
 * 返回的 `start` / `end` 是这一行内的字符下标（end 不含）；xterm 的坐标是
 * 1 基、end 含，换算在调用那一侧做。
 */

export type TermLink =
  | {
      kind: "path";
      /** 屏幕上显示的那段文字（可能带 `:行号`） */
      text: string;
      /** 去掉行号后的远端路径 */
      path: string;
      /** `nginx.conf:42` 里的 42；没有行号就没有这个字段 */
      line?: number;
      start: number;
      end: number;
    }
  | {
      kind: "ssh";
      text: string;
      user: string;
      host: string;
      port?: number;
      start: number;
      end: number;
    };

/** 路径里允许出现的字符：够覆盖常见文件名，遇到引号、中文、括号就断开 */
const SEG = "[\\w.@%+~-]+";
const PATH_RE = new RegExp(`/(${SEG}(?:/${SEG})*)(?::(\\d{1,6}))?`, "g");
/** 空格分隔的 ssh 命令；`-p` 放在 user@host 前面，和手册里的写法一致 */
const SSH_RE = /(?:^|\s)ssh\s+(?:-p\s*(\d{1,5})\s+)?(?:([\w.-]+)@)?([\w.-]+)(?=\s|$)/g;

/** 路径左边紧挨着这些字符时它不是一条路径（URL 尾巴、相对路径、另一个路径） */
const LEFT_BAD = new Set([":", "/", "\\", "=", "@"]);

export function scanLinks(line: string): TermLink[] {
  const out: TermLink[] = [];
  const taken: Array<[number, number]> = [];

  const free = (from: number, to: number) => taken.every(([a, b]) => to <= a || from >= b);

  // ssh 先扫：`ssh` 后面的主机名可能长在路径片段里，先占位更稳
  for (const m of line.matchAll(SSH_RE)) {
    const host = m[3];
    if (!looksLikeHost(host)) continue;
    const start = m.index! + m[0].indexOf("ssh");
    const end = m.index! + m[0].length;
    if (!free(start, end)) continue;
    taken.push([start, end]);
    out.push({
      kind: "ssh",
      text: line.slice(start, end),
      user: m[2] || "",
      host,
      port: m[1] ? Number(m[1]) : undefined,
      start,
      end,
    });
  }

  for (const m of line.matchAll(PATH_RE)) {
    const start = m.index!;
    const raw = m[0];
    const end = start + raw.length - trailingPunct(raw);
    const left = start > 0 ? line[start - 1] : "";
    if (left && (LEFT_BAD.has(left) || /\w/.test(left))) continue;
    if (!free(start, end)) continue;
    // `https:/a/b` 这种被转义过的 URL，以及中间夹了别的东西的写法
    if (line.slice(Math.max(0, start - 6), start).includes("://")) continue;

    taken.push([start, end]);
    // 句末的 `.` 会被词法一起吃进来（`app.log.`），去掉再当路径用
    const seg = m[1].replace(/[.,;:)\]}'"]+$/, "");
    if (!seg) continue;
    out.push({
      kind: "path",
      text: line.slice(start, end),
      path: `/${seg}`,
      line: m[2] ? Number(m[2]) : undefined,
      start,
      end,
    });
  }

  return out.sort((a, b) => a.start - b.start);
}

/** 结尾的标点不属于路径本身：`见 /etc/hosts.` 里的句号是句子的一部分 */
function trailingPunct(raw: string) {
  let n = 0;
  while (n < raw.length && /[.,;:)\]}'"]/.test(raw[raw.length - 1 - n])) n += 1;
  return n;
}

/** 主机名判定：有点（`10.0.0.9`、`a.example.com`）或是 localhost */
function looksLikeHost(host: string): boolean {
  if (!host) return false;
  if (host === "localhost") return true;
  return /^[\w-]+(\.[\w-]+)+$/.test(host);
}
