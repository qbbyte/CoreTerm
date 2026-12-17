/**
 * 一个终端标签的连接生命周期：连接、断线自动重连、主机密钥确认、主动断开。
 *
 * `connect` 与 `scheduleRetry` 互相调用（重连失败还要再排下一轮），所以必须
 * 放在同一个模块里，不能按「连接」「重连」再往下切。
 *
 * 终端实例本身不归这里管，只通过 `term` / `fit` 两个 getter 取用 ——
 * 这样 xterm 什么时候 build、什么时候 dispose 都不会牵扯连接逻辑。
 */

import type { ComputedRef, Ref } from "vue";
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import type { UnlistenFn } from "@tauri-apps/api/event";
import { listen } from "@tauri-apps/api/event";
import type { FitAddon } from "@xterm/addon-fit";
import type { Terminal } from "@xterm/xterm";
import {
  type SessionMeta,
  attachSessionLog,
  clearTabSession,
  consumeAutoConnect,
  loadCredential,
  loadKeyPassphrase,
  logNameFor,
  oneLineScript,
  openBookmarkedForwards,
  refreshForwards,
  probeOs,
  resetSftp,
  resetSysmon,
  saveCredential,
  saveKeyPassphrase,
  setTabSession,
  setTabStatus,
  startForward,
  stopSessionLog,
  store,
  syncSftp,
} from "../../store";
import type { ErrorPayload, ProxyConfig } from "../../types";
import { b64ToBytes, makeDecoder } from "../../utils/bytes";
import { encodingLabel } from "../../utils/encoding";
import { forgetHost, ptyInput, sshConnect, sshDisconnect } from "../../api/ssh";
import { localOpen } from "../../api/localterm";
import { dockerExecOpen } from "../../api/docker";

export interface ConnectForm {
  host: string;
  port: number;
  user: string;
  password: string;
  /** 私钥认证时的文件路径与口令 */
  keyPath: string;
  passphrase: string;
}

export interface PendingKey {
  host: string;
  port: number;
  fingerprint: string;
  keyType: string;
}

export interface MismatchInfo {
  host: string;
  port: number;
  fingerprint: string;
  storedFingerprint: string;
}

/** 断线自动重连的次数上限与间隔 */
const MAX_RETRY = 3;
const RETRY_DELAY_MS = 3000;
/** 登录脚本下发延迟：等远端 shell 先把提示符画出来再输入 */
const LOGIN_SCRIPT_DELAY_MS = 400;
/** 系统识别失败后的重试间隔：刚连上时通道偶有未就绪，隔一会儿再来一次就成 */
const OS_PROBE_RETRY_MS = 2500;

export function useConnection(opts: {
  tabId: string;
  active: () => boolean;
  form: Ref<ConnectForm>;
  authType: ComputedRef<"password" | "key" | "agent">;
  meta: ComputedRef<SessionMeta | undefined>;
  /** 会话配的终端字符集（WHATWG 标签）；返回空串按 UTF-8 处理 */
  encoding: () => string;
  remember: Ref<boolean>;
  /** 是否记住私钥口令（系统凭据库，按密钥路径存） */
  rememberPass: Ref<boolean>;
  term: Ref<Terminal | null>;
  fit: Ref<FitAddon | null>;
  sessionId: Ref<string>;
  errMsg: Ref<string>;
}) {
  const busy = ref(false);
  const pendingKey = ref<PendingKey | null>(null);
  const mismatch = ref<MismatchInfo | null>(null);
  /** 上一次点「信任并连接」带出去的指纹，用于识别"确认了却写不进去"的死循环 */
  const lastTriedFp = ref("");

  /** 本地终端：没有远端、没有主机密钥，连上就是起一个本机 shell */
  const isLocal = computed(() => opts.meta.value?.kind === "local");

  /** 进容器的会话：借宿主机会话的连接开一条通道，不走 ssh_connect */
  const isContainer = computed(() => opts.meta.value?.kind === "container");

  let retryCount = 0;
  let retryTimer: number | null = null;
  /** 用户主动断开或组件已卸载：此时绝不再自动重连 */
  let manualClose = false;
  let unmounted = false;
  let unlistenData: UnlistenFn | null = null;
  let unlistenExit: UnlistenFn | null = null;
  // 有状态增量解码：跨包截断的多字节字符不会乱码。
  // 编码是会话级配置（老系统常见 GBK / Big5），这里必须用 let ——
  // 切换编码时整体换一个解码器，闭包里读的是最新那个。
  let decoder = makeDecoder(opts.encoding() || "utf-8");

  // 切换编码立刻生效：换一个解码器即可。已经画到屏幕上的字符不重排
  //（xterm 的缓冲里存的是字符，没有"重新编码"这回事），从下一个字节起按新表解；
  // 顺手在终端里留一行灰字，免得用户对着没变化的乱码怀疑没生效。
  watch(opts.encoding, (enc) => {
    decoder = makeDecoder(enc || "utf-8");
    if (!opts.sessionId.value) return;
    opts.term.value?.writeln(
      `\r\n\x1b[90m[终端编码已切换为 ${encodingLabel(enc)}，往后的输出按新编码解码]\x1b[0m`
    );
  });

  function clearRetryTimer() {
    if (retryTimer !== null) {
      window.clearTimeout(retryTimer);
      retryTimer = null;
    }
  }

  /** 已经失败到上限时的收尾提示（终端里留一行灰字，不让用户以为卡住） */
  function giveUpRetry(reason: string) {
    retryCount = 0;
    opts.term.value?.writeln(
      `\r\n\x1b[90m[${reason}，已重试 ${MAX_RETRY} 次仍失败，请手动连接]\x1b[0m`
    );
  }

  function scheduleRetry(reason: string) {
    if (unmounted || manualClose) return;
    if (retryTimer !== null) return;
    if (retryCount >= MAX_RETRY) {
      giveUpRetry(reason);
      return;
    }
    retryCount += 1;
    const n = retryCount;
    opts.term.value?.writeln(
      `\r\n\x1b[90m[${reason}，${RETRY_DELAY_MS / 1000}s 后自动重连（${n}/${MAX_RETRY}）]\x1b[0m`
    );
    retryTimer = window.setTimeout(async () => {
      retryTimer = null;
      if (unmounted || manualClose) return;
      await connect(undefined, { auto: true });
    }, RETRY_DELAY_MS);
  }

  /** 订阅 PTY 数据与退出事件；每次重连都要重订，先解旧的 */
  async function initSessionEvents() {
    unlistenData?.();
    unlistenExit?.();
    // 新连接从一个干净的解码器开始：上一个会话留下的半截多字节字符不带到这一条里
    decoder = makeDecoder(opts.encoding() || "utf-8");

    unlistenData = await listen<{ id: string; data: string }>("pty:data", (e) => {
      if (e.payload.id !== opts.sessionId.value) return;
      opts.term.value?.write(decoder.decode(b64ToBytes(e.payload.data), { stream: true }));
    });
    unlistenExit = await listen<{ id: string }>("pty:exit", (e) => {
      if (e.payload.id !== opts.sessionId.value) return;
      const deadId = opts.sessionId.value;
      opts.sessionId.value = "";
      clearTabSession(opts.tabId);
      // 会话没了，日志也到此为止：Rust 侧在 pty:exit 上已经封口，
      // 这里清掉界面上的「录制中」标记
      stopSessionLog(deadId);
      // 通道关闭后 Rust 侧不会自己摘会话，这里补一刀：
      // 顺带把该会话的端口转发停掉，不然本地端口会一直被占着
      resetSftp();
      resetSysmon();
      if (!isLocal.value) void sshDisconnect(deadId).catch(() => {});
      if (unmounted || manualClose) {
        opts.term.value?.writeln("\r\n\x1b[90m[连接已关闭]\x1b[0m");
        return;
      }
      // 本地 shell 敲 `exit` 是自己结束，不是网络抖动：再起一个空 shell 只会莫名其妙
      if (isLocal.value) return;
      // 容器里敲 `exit` 同理：容器会话结束就留在原地，退出前的输出往往是现场
      if (isContainer.value) {
        opts.term.value?.writeln(
          "\r\n\x1b[90m[容器会话已结束，标签留着 —— 要看输出就往上翻]\x1b[0m"
        );
        return;
      }
      // 非用户主动断开（网络抖动、服务器踢人、超时）才走自动重连
      scheduleRetry("连接已断开");
    });
  }

  /**
   * 跳板机密码不落 sessions.json：内存里没有就按跳板机自己的 host/port/user
   * 去系统凭据库取一次，取不到就让后端报认证失败。
   */
  async function resolveProxy(): Promise<ProxyConfig | null> {
    const base = opts.meta.value?.proxy;
    if (!base || base.kind === "direct") return base ?? null;
    if (base.kind === "socks5") return base;
    if (base.kind === "chain") {
      // 每一跳各按自己的 host/port/user 取一次密码，按密钥路径取一次口令；
      // 取不到就交后端报认证失败
      const hops = await Promise.all(
        base.hops.map(async (h) => {
          const next = { ...h };
          const mode = next.authType ?? "inherit";
          if (
            mode !== "agent" &&
            mode !== "key" &&
            !next.password &&
            (mode === "password" || !next.keyPath)
          ) {
            const saved = await loadCredential({
              host: h.host,
              port: h.port,
              user: h.user,
            }).catch(() => "");
            if (saved) next.password = saved;
          }
          if (mode !== "agent" && mode !== "password" && next.keyPath && !next.keyPassphrase) {
            const pass = await loadKeyPassphrase(next.keyPath).catch(() => "");
            if (pass) next.keyPassphrase = pass;
          }
          return next;
        })
      );
      return { kind: "chain", hops };
    }
    const jump = { ...base };
    const mode = jump.authType ?? "inherit";
    if (
      mode !== "agent" &&
      mode !== "key" &&
      !jump.password &&
      (mode === "password" || !jump.keyPath)
    ) {
      const saved = await loadCredential({
        host: jump.host,
        port: jump.port,
        user: jump.user,
      });
      if (saved) jump.password = saved;
    }
    if (mode !== "agent" && mode !== "password" && jump.keyPath && !jump.keyPassphrase) {
      const pass = await loadKeyPassphrase(jump.keyPath).catch(() => "");
      if (pass) jump.keyPassphrase = pass;
    }
    return jump;
  }

  /** 连接前按容器算出真实行列：后端按这个尺寸建 PTY，vim / htop 首屏不会闪 */
  function measurePty() {
    try {
      opts.fit.value?.fit();
      const dim = opts.fit.value?.proposeDimensions();
      return {
        cols: dim?.cols ?? opts.term.value?.cols ?? 0,
        rows: dim?.rows ?? opts.term.value?.rows ?? 0,
      };
    } catch {
      // 容器尚不可测时交给后端缺省值
      return { cols: 0, rows: 0 };
    }
  }

  /** 本地终端：起一个本机 shell，之后的输入输出与 SSH 走完全同一条通道 */
  async function connectLocal() {
    busy.value = true;
    manualClose = false;
    opts.errMsg.value = "";
    setTabStatus(opts.tabId, "connecting");
    const { cols, rows } = measurePty();
    try {
      const res = await localOpen({
        shell: opts.meta.value?.localShell ?? "",
        cols: cols || undefined,
        rows: rows || undefined,
        logName: logNameFor(opts.meta.value),
      });
      opts.sessionId.value = res.sessionId;
      setTabSession(opts.tabId, res.sessionId, res.shell);
      attachSessionLog(res.sessionId, res.logPath, opts.meta.value);
      retryCount = 0;
      clearRetryTimer();
      await initSessionEvents();
      await nextTick();
      if (opts.active()) {
        opts.fit.value?.fit();
        opts.term.value?.focus();
      }
    } catch (e) {
      setTabStatus(opts.tabId, "error");
      opts.errMsg.value = (e as { message?: string })?.message ?? String(e);
    } finally {
      busy.value = false;
    }
  }

  /**
   * 进容器：借宿主机会话的连接开一条 PTY 通道。
   *
   * 不重新握手、不重新认证 —— 宿主机会话还在，这一条就能起来；
   * 宿主机那条已经断了（或标签已关）时给一句能懂的话，不硬连。
   */
  async function connectContainer() {
    const m = opts.meta.value;
    const hostId = m?.containerHostId ?? "";
    const container = m?.containerName ?? "";
    if (!hostId || !container) {
      opts.errMsg.value = "这条容器会话不知道属于哪台机器，关掉后从「容器」页重新进";
      return;
    }
    busy.value = true;
    manualClose = false;
    opts.errMsg.value = "";
    setTabStatus(opts.tabId, "connecting");
    const { cols, rows } = measurePty();
    try {
      const res = await dockerExecOpen(hostId, container, cols || undefined, rows || undefined);
      opts.sessionId.value = res.sessionId;
      setTabSession(opts.tabId, res.sessionId, `${container} · ${res.shell}`);
      retryCount = 0;
      clearRetryTimer();
      await initSessionEvents();
      await nextTick();
      if (opts.active()) {
        opts.fit.value?.fit();
        opts.term.value?.focus();
      }
    } catch (e) {
      setTabStatus(opts.tabId, "error");
      opts.errMsg.value = (e as { message?: string })?.message ?? String(e);
    } finally {
      busy.value = false;
    }
  }

  async function connect(acceptFingerprint?: string, connOpts?: { auto?: boolean }) {
    if (busy.value) return;
    if (isLocal.value) {
      await connectLocal();
      return;
    }
    if (isContainer.value) {
      await connectContainer();
      return;
    }
    const form = opts.form.value;
    if (!form.host.trim()) {
      opts.errMsg.value = "请填写主机地址";
      return;
    }
    // 手动发起的新连接要清掉上一次"主动断开"的标记，否则新会话断线不会自动重连
    if (!connOpts?.auto) manualClose = false;
    // 自动重连时若内存里没有密码，再从凭据库取一次，避免"记住了密码却重连失败"；
    // 密钥 / agent 认证同样适用 —— 多因子服务器的第二因子就是这条密码
    if (connOpts?.auto && !form.password && opts.remember.value && opts.meta.value) {
      const saved = await loadCredential(opts.meta.value).catch(() => null);
      if (saved) form.password = saved;
    }
    // 私钥认证：内存里没有口令时先查凭据库 —— 重启后自动恢复工作区也能连上
    if (opts.authType.value === "key" && !form.passphrase && form.keyPath.trim()) {
      form.passphrase = await loadKeyPassphrase(form.keyPath.trim()).catch(() => "");
      if (form.passphrase) opts.rememberPass.value = true;
    }
    busy.value = true;
    if (!connOpts?.auto) opts.errMsg.value = "";
    setTabStatus(opts.tabId, "connecting");

    // 连接前先按容器算出真实行列，随首包 PTY 申请一起下发，
    // 避免后端先按 32 行建 PTY、fit 完再 resize 造成 vim/htop 首屏闪一下
    const { cols, rows } = measurePty();

    try {
      const proxy = await resolveProxy();
      const useAgent = opts.authType.value === "agent";
      const res = await sshConnect({
        host: form.host,
        port: Number(form.port) || 22,
        user: form.user,
        // 密钥 / agent 认证也会带上：服务器要求 publickey+password 两步时，
        // 这个值就是第二因子；单因子服务器会直接忽略
        password: form.password,
        keyPath: opts.authType.value === "key" ? form.keyPath : null,
        keyPassphrase: opts.authType.value === "key" ? form.passphrase || null : null,
        useAgent,
        // ForwardAgent 与会话一起存；本地终端没有这个开关，读出来就是 undefined
        forwardAgent: !!opts.meta.value?.forwardAgent,
        acceptFingerprint: acceptFingerprint ?? null,
        cols: cols || undefined,
        rows: rows || undefined,
        proxy,
        // 认证提问（OTP / 2FA）要弹回这个标签，多标签并行连接时不会串台
        clientId: opts.tabId,
        // 日志文件由后端在申请 PTY 时一起开好，登录 banner 与首个提示符不会漏
        logName: logNameFor(opts.meta.value),
      });
      opts.sessionId.value = res.session_id;
      setTabSession(opts.tabId, res.session_id, res.banner);
      // 每条连接一份新日志：文件名带时间戳，重连不会覆盖上一次的文件
      attachSessionLog(res.session_id, res.log_path, opts.meta.value);
      // 连上就清零计数，下次断线重新给满 3 次机会
      retryCount = 0;
      manualClose = false;
      clearRetryTimer();

      // 勾了"记住密码"才写凭据库，且只写成功连上的密码；
      // 密钥 / agent 认证下这条密码是两步认证的第二因子，同样值得记住
      if (opts.remember.value && form.password) {
        saveCredential(
          {
            host: form.host,
            port: Number(form.port) || 22,
            user: form.user,
          },
          form.password
        ).catch(() => {});
      }
      // 私钥口令同理：只有认证成功才写，免得把错口令存进去
      if (
        opts.rememberPass.value &&
        opts.authType.value === "key" &&
        form.passphrase &&
        form.keyPath.trim()
      ) {
        saveKeyPassphrase(form.keyPath.trim(), form.passphrase).catch(() => {});
      }

      await initSessionEvents();

      // 顺带认一下远端是什么系统：只跑一次、结果写回会话，失败完全不影响连接。
      // 放在转发之前是因为它更快（一条 `cat`），早一点回填图标用户能立刻看到。
      // 失败再来一次：刚连上时偶尔会撞上 sshd 还在初始化通道，第二次基本都成。
      if (opts.sessionId.value) {
        const sid = opts.sessionId.value;
        const meta = opts.meta.value ? { ...opts.meta.value } : undefined;
        void probeOs(sid, meta, true).then((ok) => {
          if (!ok) setTimeout(() => void probeOs(sid, meta), OS_PROBE_RETRY_MS);
        });
      }

      // 会话里存过转发规则就连上自动开：单条失败只跳过这一条，不打断终端
      const plan = opts.meta.value?.forwards ?? [];
      if (plan.length && opts.sessionId.value) {
        for (const rule of plan) {
          const { id: _drop, ...rest } = rule;
          await startForward(rest, opts.sessionId.value || undefined).catch(() => {});
        }
        if (opts.active()) void refreshForwards();
      }

      // 全局收藏里勾了「连上就开」的规则同样补一遍：跨会话也能用同一条本地端口映射
      if (opts.sessionId.value) {
        await openBookmarkedForwards(opts.sessionId.value).catch(() => {});
      }

      await nextTick();
      if (opts.active()) {
        opts.fit.value?.fit();
        opts.term.value?.focus();
        syncSftp();
      }

      // 登录后自动执行（典型用途：彩色提示符、ls 别名），只作用于当前会话
      const cmd = oneLineScript(store.ui.loginScript);
      if (cmd && opts.sessionId.value) {
        const sid = opts.sessionId.value;
        // 压成一行只回显一次；再 clear 一次把回显擦掉，屏幕上只留新的彩色提示符
        const text = store.ui.loginScriptClear ? `${cmd}; clear` : cmd;
        setTimeout(() => {
          if (opts.sessionId.value === sid) ptyInput(sid, text + "\n").catch(() => {});
        }, LOGIN_SCRIPT_DELAY_MS);
      }
    } catch (e) {
      // hostKey 类错误必然带 host / port / fingerprint，但 ErrorPayload 里它们是
      // 可选的；这里收窄成必填，省去下游一堆非空判断
      const err = e as ErrorPayload & { host: string; port: number; fingerprint: string };
      const keyIssue = err?.kind === "hostKeyUnknown" || err?.kind === "hostKeyMismatch";
      // 自动重连的中途失败：不弹错误、不刷状态，直接安排下一轮；
      // 主机密钥问题属于安全事件，必须停下来让用户处理
      if (connOpts?.auto && !keyIssue) {
        if (retryCount < MAX_RETRY) {
          scheduleRetry("重连失败");
        } else {
          setTabStatus(opts.tabId, "error");
          opts.errMsg.value = err?.message ?? String(e);
          giveUpRetry("重连失败");
        }
        return;
      }
      setTabStatus(opts.tabId, "error");
      if (err?.kind === "hostKeyUnknown") {
        if (lastTriedFp.value && err.fingerprint === lastTriedFp.value) {
          // 已确认过同一指纹却又回到未知状态，说明 known_hosts 没写成功
          opts.errMsg.value = "已确认指纹，但 known_hosts 写入失败（检查目录权限后重试）";
          lastTriedFp.value = "";
        }
        pendingKey.value = {
          host: err.host,
          port: err.port,
          fingerprint: err.fingerprint,
          keyType: err.keyType ?? "未知",
        };
      } else if (err?.kind === "hostKeyMismatch") {
        mismatch.value = {
          host: err.host,
          port: err.port,
          fingerprint: err.fingerprint,
          storedFingerprint: err.storedFingerprint ?? "未知",
        };
      } else {
        opts.errMsg.value = err?.message ?? String(e);
      }
    } finally {
      busy.value = false;
    }
  }

  async function trustAndConnect() {
    const p = pendingKey.value;
    if (!p) return;
    lastTriedFp.value = p.fingerprint;
    pendingKey.value = null;
    await connect(p.fingerprint);
  }

  async function forgetAndRetry() {
    const m = mismatch.value;
    if (!m) return;
    await forgetHost(m.host, m.port).catch(() => {});
    mismatch.value = null;
    // 旧记录也可能来自系统 ~/.ssh/known_hosts（应用不去改它），所以把本次指纹
    // 当作"用户已确认"带回去：后端会把它写进应用自己的 known_hosts 覆盖旧记录。
    lastTriedFp.value = m.fingerprint;
    await connect(m.fingerprint);
  }

  function disconnect() {
    const sid = opts.sessionId.value;
    if (!sid) return;
    manualClose = true;
    clearRetryTimer();
    retryCount = 0;
    sshDisconnect(sid).catch(() => {});
    stopSessionLog(sid);
    opts.sessionId.value = "";
    clearTabSession(opts.tabId);
    opts.term.value?.writeln("\r\n\x1b[90m[连接已关闭]\x1b[0m");
  }

  onMounted(async () => {
    // 等一拍再连：终端实例与容器尺寸都在同一轮 mounted 里建，早连只能拿到默认 120x32。
    await nextTick();
    // 本地终端没有地址与凭据，打开标签就该直接可用，不必再点一次「连接」。
    // 容器会话同理：宿主机已经在连着，这条通道直接就开。
    if (isLocal.value || isContainer.value) {
      await connect();
      return;
    }
    // 工作区恢复出来的标签自动连一次。要不要连、能不能连在恢复那一侧就判过了
    //（只放行 agent / 有私钥 / 记得住密码的会话），这里只负责取许可并补密码。
    if (!consumeAutoConnect(opts.tabId)) return;
    if (opts.authType.value === "password" && !opts.form.value.password && opts.meta.value) {
      const saved = await loadCredential(opts.meta.value).catch(() => null);
      if (saved) opts.form.value.password = saved;
    }
    if (opts.authType.value === "password" && !opts.form.value.password) {
      // 凭据库里的密码被清了：别硬连成一次认证失败，直接告诉用户该做什么
      opts.errMsg.value = "已恢复标签，但密码不在凭据库，点「连接」重新输入";
      return;
    }
    await connect();
  });

  onBeforeUnmount(() => {
    // 组件销毁（关标签 / 删会话）时兜底断连，避免连接泄漏
    unmounted = true;
    clearRetryTimer();
    const sid = opts.sessionId.value;
    if (sid) {
      sshDisconnect(sid).catch(() => {});
      stopSessionLog(sid);
    }
    unlistenData?.();
    unlistenExit?.();
    opts.sessionId.value = "";
    if (store.activeTab === opts.tabId) {
      resetSftp();
      resetSysmon();
    }
  });

  return { busy, pendingKey, mismatch, connect, disconnect, trustAndConnect, forgetAndRetry };
}
