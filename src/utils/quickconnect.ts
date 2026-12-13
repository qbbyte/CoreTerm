/**
 * 快速连接地址解析。
 *
 * 支持 `user@host`、`user@host:2222`、`ssh://user@host:2222/` 与 IPv6 的
 * `user@[::1]:22`。用户名不允许省略 —— 猜一个默认用户名连上去，认证失败时
 * 用户还得回来改，不如当场说清楚要怎么写。
 */

export interface QuickTarget {
  user: string;
  host: string;
  port: number;
}

export type QuickParse =
  | { ok: true; target: QuickTarget }
  | { ok: false; error: string };

function parsePort(text: string): { ok: true; port: number } | { ok: false; error: string } {
  if (!/^\d+$/.test(text)) return { ok: false, error: "端口必须是数字" };
  const port = Number(text);
  if (!Number.isInteger(port) || port < 1 || port > 65535) {
    return { ok: false, error: "端口要在 1–65535 之间" };
  }
  return { ok: true, port };
}

export function parseQuickTarget(raw: string): QuickParse {
  let text = raw.trim();
  if (!text) return { ok: false, error: "请输入 user@host" };
  if (/^ssh:\/\//i.test(text)) text = text.slice(6);
  // 允许末尾带一个路径分隔符：从别处复制来的地址常带 `/`
  text = text.replace(/\/+$/, "");
  if (/\s/.test(text)) return { ok: false, error: "地址里不能有空格" };

  const at = text.lastIndexOf("@");
  if (at < 0) return { ok: false, error: "请按 user@host 填写，例如 root@10.0.0.8" };
  const user = text.slice(0, at).trim();
  const rest = text.slice(at + 1).trim();
  if (!user) return { ok: false, error: "缺少用户名，请按 user@host 填写" };
  if (!rest) return { ok: false, error: "缺少主机地址" };

  let host = rest;
  let port = 22;

  if (rest.startsWith("[")) {
    // IPv6：[::1] 或 [::1]:2200
    const close = rest.indexOf("]");
    if (close < 0) return { ok: false, error: "IPv6 地址缺少右方括号" };
    host = rest.slice(1, close);
    const tail = rest.slice(close + 1);
    if (tail) {
      if (!tail.startsWith(":")) return { ok: false, error: "IPv6 地址后面只能跟端口" };
      const parsed = parsePort(tail.slice(1));
      if (!parsed.ok) return parsed;
      port = parsed.port;
    }
  } else {
    const colon = rest.lastIndexOf(":");
    if (colon >= 0) {
      // 不带方括号的 IPv6 会有多个冒号，无法区分哪个是端口
      if (rest.indexOf(":") !== colon) {
        return { ok: false, error: "IPv6 地址请用 [ ] 包起来，例如 user@[::1]:22" };
      }
      host = rest.slice(0, colon);
      const parsed = parsePort(rest.slice(colon + 1));
      if (!parsed.ok) return parsed;
      port = parsed.port;
    }
  }

  if (!host) return { ok: false, error: "缺少主机地址" };
  if (host.includes("/") || host.includes("@")) {
    return { ok: false, error: "主机地址里不能有 / 或 @" };
  }

  return { ok: true, target: { user, host, port } };
}
