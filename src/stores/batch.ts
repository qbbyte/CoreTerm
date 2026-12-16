/**
 * 多机批量执行：一批主机跑同一条命令，逐台把结果收回来。
 *
 * 只有这一处需要"并发"：一次开十几条 SSH 连着敲，容易被目标机的 fail2ban
 * 当成爆破；所以默认同时 4 台，跑完一台补下一台。每台的结果都是独立一次
 * `batch_exec` 调用，某台超时或认证失败不会拖累其余主机。
 */

import { batchExec } from "../api/batch";
import type { BatchResult, ConnectOptions, ProxyConfig, SessionMeta } from "../types";
import { errText } from "../utils/error";
import { loadCredential } from "./credential";
import { pushLog } from "./eventlog";
import { store } from "./state";

/** 用户点了「停止」：排队的台数不再发起，跑着的那台让它跑完 */
let stopRequested = false;

function blankResult(meta: SessionMeta): BatchResult {
  return {
    key: crypto.randomUUID(),
    sessionId: meta.id,
    name: meta.name,
    host: `${meta.user}@${meta.host}${meta.port !== 22 ? `:${meta.port}` : ""}`,
    user: meta.user,
    status: "queued",
    durationMs: 0,
    exitCode: -1,
    stdout: "",
    stderr: "",
    error: "",
  };
}

/** 跳板密码不落盘，和终端连接时一样按三元组去系统凭据库补一次 */
async function resolveProxy(meta: SessionMeta): Promise<ProxyConfig | null> {
  const proxy = meta.proxy ?? null;
  if (!proxy) return null;
  if (proxy.kind === "chain") {
    const hops = await Promise.all(
      proxy.hops.map(async (h) => {
        if (h.password || h.keyPath) return h;
        const saved = await loadCredential({
          host: h.host,
          port: h.port,
          user: h.user,
        }).catch(() => null);
        return saved ? { ...h, password: saved } : h;
      })
    );
    return { kind: "chain", hops };
  }
  if (proxy.kind !== "jump") return proxy;
  if (proxy.password || proxy.keyPath) return proxy;
  const saved = await loadCredential({
    host: proxy.host,
    port: proxy.port,
    user: proxy.user,
  });
  return saved ? { ...proxy, password: saved } : proxy;
}

/**
 * 把会话配置翻译成一次连接需要的参数。
 *
 * 密码模式必须能从系统凭据库取到密码 —— 批量执行不会中途弹输入框，
 * 所以没存密码的主机直接判定为"跑不了"，并明确告诉用户怎么补。
 */
async function optionsFor(meta: SessionMeta): Promise<ConnectOptions> {
  const authType = meta.authType ?? "password";
  let password = "";
  if (authType === "password") {
    password = await loadCredential(meta);
    if (!password) {
      throw new Error("本机没有这台主机的密码：先在终端里勾「记住密码」连一次再批量执行");
    }
  }
  if (authType === "key" && !meta.keyPath) {
    throw new Error("会话没配私钥路径");
  }
  return {
    host: meta.host,
    port: meta.port,
    user: meta.user,
    password,
    keyPath: authType === "key" ? (meta.keyPath ?? null) : null,
    keyPassphrase: null,
    useAgent: authType === "agent",
    acceptFingerprint: null,
    proxy: await resolveProxy(meta),
  };
}

async function runOne(res: BatchResult, meta: SessionMeta, command: string): Promise<void> {
  res.status = "running";
  const t0 = performance.now();
  try {
    const opts = await optionsFor(meta);
    const out = await batchExec(opts, command, store.batch.timeout);
    res.stdout = out.stdout;
    res.stderr = out.stderr;
    res.exitCode = out.exitCode;
    // -1 表示远端没回退出码（有些精简 shell / 特殊命令），按成功展示但标注出来
    res.status = out.exitCode === 0 || out.exitCode === -1 ? "ok" : "fail";
  } catch (e) {
    res.status = "fail";
    res.error = errText(e, "执行失败");
  } finally {
    res.durationMs = Math.round(performance.now() - t0);
  }
}

export function stopBatch() {
  stopRequested = true;
}

/** 跑一整批；同一条命令只取一次，循环里不再重复 trim */
export async function runBatch() {
  if (store.batch.running) return;
  const command = store.batch.command.trim();
  if (!command) throw new Error("先填一条要执行的命令");

  const metas = store.sessions.filter((s) => store.batch.selected.includes(s.id));
  if (!metas.length) throw new Error("先选至少一台主机");

  stopRequested = false;
  store.batch.running = true;
  store.batch.results = metas.map(blankResult);

  const concurrency = Math.max(1, Math.min(store.batch.concurrency, metas.length));
  let next = 0;

  async function worker() {
    for (;;) {
      if (stopRequested) return;
      const i = next;
      next += 1;
      if (i >= metas.length) return;
      await runOne(store.batch.results[i], metas[i], command);
    }
  }

  try {
    await Promise.all(Array.from({ length: concurrency }, () => worker()));
  } finally {
    // 没轮到的那些留在 queued：停止时它们是"没跑"，不该显示成失败
    for (const r of store.batch.results) {
      if (r.status === "queued" && stopRequested) r.error = "已停止，未执行";
    }
    store.batch.running = false;
    const ok = store.batch.results.filter((r) => r.status === "ok").length;
    const failed = store.batch.results.filter((r) => r.status === "fail").length;
    pushLog(
      failed ? "warn" : "info",
      "批量",
      `批量执行结束：成功 ${ok}，失败 ${failed}，共 ${store.batch.results.length} 台`
    );
  }
}
