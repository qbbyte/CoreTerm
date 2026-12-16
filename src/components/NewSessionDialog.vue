<script setup lang="ts">
import { ref, watch, computed } from "vue";
import { X, FolderOpen, ChevronRight, Plus, KeyRound, Check, Copy } from "lucide-vue-next";
import { open } from "@tauri-apps/plugin-dialog";
import { sshKeyGenerate, sshKeyInspect } from "../api/key";
import type { SshKeyInfo } from "../types";
import {
  store,
  dropAdhocSession,
  focusActiveTerminal,
  loadCredential,
  loadKeyPassphrase,
  saveCredential,
  saveKeyPassphrase,
  upsertSession,
  type ProxyConfig,
  type SessionMeta,
} from "../store";
import { errText } from "../utils/error";
import { allGroupPaths, normalizeGroup } from "../utils/groups";
import ModalDialog from "./common/ModalDialog.vue";

type ProxyKind = "direct" | "socks5" | "jump";

/** 跳板链里的一跳（表单态：密码只在内存里，保存时按勾选写凭据库） */
interface HopDraft {
  host: string;
  port: number;
  user: string;
  password: string;
  keyPath: string;
  /** 加密私钥的口令：按私钥路径托管，勾选才写入凭据库 */
  passphrase: string;
  savePassword: boolean;
  savePassphrase: boolean;
}

function blankHop(): HopDraft {
  return {
    host: "",
    port: 22,
    user: "root",
    password: "",
    keyPath: "",
    passphrase: "",
    savePassword: false,
    savePassphrase: false,
  };
}

const form = ref({
  name: "",
  group: "",
  host: "",
  port: 22,
  user: "root",
  savePassword: false,
  authType: "password" as "password" | "key" | "agent",
  keyPath: "",
  /** 连上后是否自动记录终端输出；新建时跟随设置里的默认值 */
  autoLog: false,
  /** 连上后是否把本机 ssh-agent 转发给远端（ssh -A） */
  forwardAgent: false,
  proxyKind: "direct" as ProxyKind,
  proxyHost: "",
  proxyPort: 1080,
  proxyUser: "root",
  /** 跳板链：hops[0] 最外层，依次往里穿 */
  hops: [blankHop()] as HopDraft[],
});
const err = ref("");
const busy = ref(false);
/** 生成密钥的短忙标记：只锁那一个按钮，不影响整表单 */
const keyBusy = ref(false);

const proxyOpen = ref(false);

/** 已有分组路径（含空目录），作为输入建议：想放进「生产/华东」不必手打一遍 */
const groupHints = computed(() => allGroupPaths(store.sessions, store.emptyGroups));

/** 切换途径时给出该类型惯用端口，省得用户手改 */
function setProxyKind(kind: ProxyKind) {
  form.value.proxyKind = kind;
  form.value.proxyPort = kind === "jump" ? 22 : 1080;
}

function addHop() {
  form.value.hops.push(blankHop());
}

/** 只剩一跳时不给删：链是空的就没法连 */
function removeHop(i: number) {
  if (form.value.hops.length <= 1) return;
  form.value.hops.splice(i, 1);
}

/** 选私钥文件：用系统文件选择器，避免手打路径出错 */
async function pickKey(target: "host" | "proxy" = "host", hopIndex = 0) {
  const picked = await open({
    multiple: false,
    directory: false,
    title: target === "proxy" ? "选择跳板机私钥" : "选择私钥文件",
  });
  if (typeof picked !== "string") return;
  if (target === "proxy") {
    form.value.hops[hopIndex].keyPath = picked;
  } else {
    form.value.keyPath = picked;
  }
}

/** 在应用密钥目录生成一把 ed25519，直接把路径填进表单 */
async function generateKey() {
  if (keyBusy.value) return;
  keyBusy.value = true;
  err.value = "";
  try {
    const info = await sshKeyGenerate("id_ed25519");
    form.value.authType = "key";
    form.value.keyPath = info.privatePath;
  } catch (e) {
    err.value = errText(e, "生成密钥失败");
  } finally {
    keyBusy.value = false;
  }
}

/** 选中私钥后直接显示指纹，省得用户为了复制公钥再跑一趟设置页 */
const keyInfo = ref<SshKeyInfo | null>(null);
const keyCopied = ref(false);
let keyProbe: number | null = null;

watch(
  () => [form.value.authType, form.value.keyPath] as const,
  ([auth, path]) => {
    if (keyProbe !== null) window.clearTimeout(keyProbe);
    keyCopied.value = false;
    if (auth !== "key" || !path.trim()) {
      keyInfo.value = null;
      return;
    }
    // 路径是一边输入一边变化的：压一下延迟，别每敲一个字符就读一次文件
    keyProbe = window.setTimeout(async () => {
      try {
        keyInfo.value = await sshKeyInspect(path.trim());
      } catch {
        // 路径没输完或不是密钥文件：这里不打扰，连接时后端会给准确错误
        keyInfo.value = null;
      }
    }, 450);
  },
  { immediate: true }
);

async function copyPublicKey() {
  if (!keyInfo.value) return;
  try {
    await navigator.clipboard.writeText(keyInfo.value.publicKey);
    keyCopied.value = true;
    setTimeout(() => (keyCopied.value = false), 1200);
  } catch {
    keyCopied.value = false;
  }
}

/** 存盘用的 proxy：不含密码，密码走系统凭据库；一跳写成 jump，多跳写 chain */ function buildProxy(): ProxyConfig | null {
  const kind = form.value.proxyKind;
  if (kind === "direct") return null;
  if (kind === "socks5") {
    return {
      kind: "socks5",
      host: form.value.proxyHost.trim(),
      port: Number(form.value.proxyPort) || 1080,
    };
  }
  const hops = form.value.hops
    .map((h) => ({
      host: h.host.trim(),
      port: Number(h.port) || 22,
      user: h.user.trim() || "root",
      keyPath: h.keyPath.trim() || undefined,
      // 口令随连接下发；sessions.json 里会被后端清掉，只靠凭据库托管
      keyPassphrase: h.passphrase.trim() || undefined,
      savePassword: h.savePassword,
    }))
    .filter((h) => h.host);
  if (!hops.length) return null;
  return hops.length === 1 ? { kind: "jump", ...hops[0] } : { kind: "chain", hops };
}

const isEdit = computed(() => !!store.ui.editing);
/** 把快速连接的临时标签收进主机库：界面按「保存为会话」展示 */
const isSavingAdhoc = computed(() => !isEdit.value && !!store.ui.saveAdhocId);

watch(
  () => store.ui.newSessionOpen,
  async (open) => {
    if (!open) return;
    err.value = "";
    // 快速连接临时会话 → 保存为会话：预填地址与账号，密码是否已托管查一次凭据库
    const adhoc = store.ui.saveAdhocId
      ? store.adhocSessions.find((s) => s.id === store.ui.saveAdhocId)
      : undefined;
    if (adhoc) {
      const saved = await loadCredential({
        host: adhoc.host,
        port: adhoc.port || 22,
        user: adhoc.user || "root",
      });
      form.value = {
        name: adhoc.name || `${adhoc.user}@${adhoc.host}`,
        group: "",
        host: adhoc.host,
        port: adhoc.port || 22,
        user: adhoc.user || "root",
        savePassword: !!saved,
        authType: "password",
        keyPath: "",
        autoLog: store.ui.autoLogDefault,
        forwardAgent: false,
        proxyKind: "direct",
        proxyHost: "",
        proxyPort: 1080,
        proxyUser: "root",
        hops: [blankHop()],
      };
      proxyOpen.value = false;
      return;
    }
    const e = store.ui.editing;
    if (!e) {
      form.value = {
        name: "",
        group: "",
        host: "",
        port: 22,
        user: "root",
        savePassword: false,
        authType: "password",
        keyPath: "",
        autoLog: store.ui.autoLogDefault,
        forwardAgent: false,
        proxyKind: "direct",
        proxyHost: "",
        proxyPort: 1080,
        proxyUser: "root",
        hops: [blankHop()],
      };
      proxyOpen.value = false;
      return;
    }
    const proxy = e.proxy;
    // 老数据只有 jump 的扁平字段，统一摊成 hops[0]
    const hops: HopDraft[] =
      proxy?.kind === "chain" && proxy.hops.length
        ? proxy.hops.map((h) => ({
            host: h.host,
            port: h.port,
            user: h.user,
            password: "",
            keyPath: h.keyPath ?? "",
            passphrase: "",
            savePassword: !!h.savePassword,
            savePassphrase: false,
          }))
        : proxy?.kind === "jump"
          ? [
              {
                host: proxy.host,
                port: proxy.port,
                user: proxy.user,
                password: "",
                keyPath: proxy.keyPath ?? "",
                passphrase: "",
                savePassword: !!proxy.savePassword,
                savePassphrase: false,
              },
            ]
          : [blankHop()];
    form.value = {
      name: e.name,
      group: e.group,
      host: e.host,
      port: e.port,
      user: e.user,
      savePassword: !!e.savePassword,
      authType: e.authType ?? "password",
      keyPath: e.keyPath ?? "",
      // 没表过态的会话（老数据）按当前默认值展示，保存后才落成显式选择
      autoLog: e.autoLog ?? store.ui.autoLogDefault,
      forwardAgent: !!e.forwardAgent,
      proxyKind:
        proxy?.kind === "socks5" ? "socks5" : proxy && proxy.kind !== "direct" ? "jump" : "direct",
      proxyHost: proxy?.kind === "socks5" ? proxy.host : "",
      proxyPort: proxy?.kind === "socks5" ? proxy.port : 1080,
      proxyUser: "root",
      hops,
    };
    proxyOpen.value = !!proxy && proxy.kind !== "direct";
    // 口令按私钥路径托管：编辑时按路径回填，用户不用每次重敲
    for (const h of form.value.hops) {
      if (!h.keyPath.trim()) continue;
      const saved = await loadKeyPassphrase(h.keyPath.trim());
      if (saved) {
        h.passphrase = saved;
        h.savePassphrase = true;
      }
    }
  }
);

function close() {
  store.ui.newSessionOpen = false;
  store.ui.editing = null;
  store.ui.saveAdhocId = "";
  focusActiveTerminal();
}

async function submit() {
  if (busy.value) return;
  if (form.value.authType === "key" && !form.value.keyPath.trim()) {
    err.value = "私钥认证需要选择私钥文件";
    return;
  }
  if (form.value.proxyKind === "socks5" && !form.value.proxyHost.trim()) {
    err.value = "请填写 SOCKS5 代理地址";
    return;
  }
  if (form.value.proxyKind === "jump" && form.value.hops.some((h) => !h.host.trim())) {
    err.value = "每一跳都要填地址";
    return;
  }
  busy.value = true;
  err.value = "";
  const proxy = buildProxy();
  // 保存临时标签：沿用临时会话的 id，保存后当前标签的连接不断、也不用重连
  const adhocId = store.ui.saveAdhocId;
  const adhoc = adhocId ? store.adhocSessions.find((s) => s.id === adhocId) : undefined;
  const base = store.ui.editing ?? adhoc;
  const payload: SessionMeta = {
    // 表单里没有的字段（终端字符集、识别到的系统、连上自动开的转发规则）
    // 要跟着旧配置带过来：后端的 upsert 是整条替换，漏一个就等于把它清空了
    ...base,
    id: base?.id ?? crypto.randomUUID(),
    name: form.value.name,
    group: normalizeGroup(form.value.group),
    host: form.value.host,
    port: Number(form.value.port) || 22,
    user: form.value.user,
    savePassword: form.value.authType !== "agent" && form.value.savePassword,
    authType: form.value.authType,
    keyPath: form.value.authType === "key" ? form.value.keyPath.trim() : "",
    autoLog: form.value.autoLog,
    forwardAgent: form.value.forwardAgent,
    proxy,
  };
  try {
    await upsertSession(payload);
    if (adhocId) dropAdhocSession(adhocId);
    focusActiveTerminal();
    // 跳板密码不落 sessions.json，勾了记住就按每跳自己的 host/port/user 写进凭据库
    for (const h of form.value.hops) {
      if (form.value.proxyKind !== "jump" || !h.savePassword || !h.password) continue;
      await saveCredential(
        { host: h.host.trim(), port: Number(h.port) || 22, user: h.user.trim() || "root" },
        h.password
      ).catch(() => {});
    }
    // 私钥口令按密钥路径托管；不勾「记住」的只随这次连接下发
    for (const h of form.value.hops) {
      if (form.value.proxyKind !== "jump" || !h.savePassphrase || !h.passphrase) continue;
      const keyPath = h.keyPath.trim();
      if (!keyPath) continue;
      await saveKeyPassphrase(keyPath, h.passphrase).catch(() => {});
    }
  } catch (e) {
    err.value = errText(e, "保存失败");
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <ModalDialog
    :open="store.ui.newSessionOpen"
    width="480px"
    :aria-label="isEdit ? '编辑会话' : isSavingAdhoc ? '保存为会话' : '新建会话'"
    class="modal-card-round"
    @close="close"
  >
    <div class="dlg-head">
      <span class="dlg-title">{{
        isEdit ? "编辑会话" : isSavingAdhoc ? "保存为会话" : "新建会话"
      }}</span>
      <button class="close" title="关闭（Esc）" @click="close">
        <X :size="14" :stroke-width="1.5" />
      </button>
    </div>

    <div class="dlg-body">
      <!-- 名称与分组并排：设计稿里对话框是两列栅格，不把每项都占满一行 -->
      <div class="row">
        <label class="field grow">
          <span class="label">名称</span>
          <input
            v-model="form.name"
            class="input"
            placeholder="例如 web-server-01"
            spellcheck="false"
            data-autofocus
          />
        </label>
        <label class="field grow">
          <span class="label">分组</span>
          <input
            v-model="form.group"
            class="input"
            list="group-hints"
            placeholder="生产/华东/Web（可留空）"
            spellcheck="false"
          />
          <datalist id="group-hints">
            <option v-for="g in groupHints" :key="g" :value="g" />
          </datalist>
        </label>
      </div>
      <div class="row">
        <label class="field grow">
          <span class="label">主机</span>
          <input v-model="form.host" class="input" placeholder="10.0.0.11" spellcheck="false" />
        </label>
        <label class="field port">
          <span class="label">端口</span>
          <input
            v-model.number="form.port"
            class="input tabular"
            placeholder="22"
            spellcheck="false"
          />
        </label>
      </div>
      <label class="field">
        <span class="label">用户名</span>
        <input v-model="form.user" class="input" placeholder="root" spellcheck="false" />
      </label>

      <!-- 连接途径：默认收起，只有需要时才占版面 -->
      <details
        class="adv"
        :open="proxyOpen"
        @toggle="proxyOpen = ($event.target as HTMLDetailsElement).open"
      >
        <summary>
          <ChevronRight :size="12" :stroke-width="2" class="adv-arrow" />
          <span>经由代理 / 跳板机</span>
          <span class="adv-state">{{
            form.proxyKind === "direct"
              ? "直连"
              : form.proxyKind === "socks5"
                ? "SOCKS5"
                : form.hops.length > 1
                  ? `跳板链 ${form.hops.length} 跳`
                  : "跳板机"
          }}</span>
        </summary>
        <div class="adv-body">
          <div class="seg">
            <button :class="{ on: form.proxyKind === 'direct' }" @click="setProxyKind('direct')">
              直连
            </button>
            <button :class="{ on: form.proxyKind === 'socks5' }" @click="setProxyKind('socks5')">
              SOCKS5
            </button>
            <button :class="{ on: form.proxyKind === 'jump' }" @click="setProxyKind('jump')">
              跳板机
            </button>
          </div>

          <template v-if="form.proxyKind === 'socks5'">
            <div class="row">
              <label class="field grow">
                <span class="label">代理地址</span>
                <input
                  v-model="form.proxyHost"
                  class="input"
                  placeholder="10.0.0.9"
                  spellcheck="false"
                />
              </label>
              <label class="field port">
                <span class="label">端口</span>
                <input v-model.number="form.proxyPort" class="input tabular" spellcheck="false" />
              </label>
            </div>
          </template>

          <!-- 跳板链：列表从上到下就是从外到里，第一跳由本机直连 -->
          <template v-if="form.proxyKind === 'jump'">
            <div v-for="(h, i) in form.hops" :key="i" class="hop">
              <div class="hop-head">
                <span class="hop-idx">{{ i + 1 }}</span>
                <span class="hop-name">
                  第 {{ i + 1 }} 跳
                  <em>{{ i === 0 ? "本机直连" : `经由第 ${i} 跳转入` }}</em>
                </span>
                <button
                  v-if="form.hops.length > 1"
                  class="hop-del"
                  title="删除这一跳"
                  @click="removeHop(i)"
                >
                  <X :size="12" :stroke-width="1.5" />
                </button>
              </div>
              <div class="row">
                <label class="field grow">
                  <span class="label">地址</span>
                  <input v-model="h.host" class="input" placeholder="10.0.0.9" spellcheck="false" />
                </label>
                <label class="field port">
                  <span class="label">端口</span>
                  <input v-model.number="h.port" class="input tabular" spellcheck="false" />
                </label>
              </div>
              <div class="row">
                <label class="field grow">
                  <span class="label">用户名</span>
                  <input v-model="h.user" class="input" spellcheck="false" />
                </label>
                <label class="field grow">
                  <span class="label">密码</span>
                  <input
                    v-model="h.password"
                    class="input"
                    type="password"
                    placeholder="私钥认证可留空"
                    spellcheck="false"
                  />
                </label>
              </div>
              <label class="field">
                <span class="label">私钥（填了就走公钥认证）</span>
                <div class="key-row">
                  <input
                    v-model="h.keyPath"
                    class="input"
                    placeholder="C:\Users\you\.ssh\id_ed25519"
                    spellcheck="false"
                  />
                  <button class="pick" title="选择私钥" @click="pickKey('proxy', i)">
                    <FolderOpen :size="13" :stroke-width="1.5" />
                  </button>
                </div>
              </label>
              <label v-if="h.keyPath.trim()" class="field">
                <span class="label">私钥口令（加密私钥才需要）</span>
                <input
                  v-model="h.passphrase"
                  class="input"
                  type="password"
                  placeholder="可留空"
                  spellcheck="false"
                />
              </label>
              <label v-if="!h.keyPath.trim()" class="check">
                <input v-model="h.savePassword" type="checkbox" />
                <span>记住这一跳的密码（存入系统凭据库）</span>
              </label>
              <label v-else class="check">
                <input v-model="h.savePassphrase" type="checkbox" />
                <span>记住这一跳的私钥口令（按私钥路径存入系统凭据库）</span>
              </label>
            </div>
            <button class="hop-add" @click="addHop">
              <Plus :size="12" :stroke-width="1.5" />
              添加一跳
            </button>
          </template>

          <p class="note">
            <template v-if="form.proxyKind === 'socks5'">
              先连代理再由它连目标；只支持无认证的 SOCKS5。
            </template>
            <template v-else>
              逐跳登录，每一跳都从上一条通道里连下一跳；每台机器的指纹各按自己的记录校验。
            </template>
          </p>
        </div>
      </details>

      <div class="field">
        <span class="label">认证方式</span>
        <div class="seg">
          <button :class="{ on: form.authType === 'password' }" @click="form.authType = 'password'">
            密码
          </button>
          <button :class="{ on: form.authType === 'key' }" @click="form.authType = 'key'">
            私钥
          </button>
          <button :class="{ on: form.authType === 'agent' }" @click="form.authType = 'agent'">
            ssh-agent
          </button>
        </div>
      </div>

      <p v-if="form.authType === 'agent'" class="note">
        由系统 ssh-agent 提供密钥，连接时依次尝试它里面的身份。Windows 需先启动「OpenSSH
        Authentication Agent」服务并 <code>ssh-add</code>；macOS / Linux 用 ssh-agent 或 1Password
        这类兼容 agent。
      </p>

      <label v-if="form.authType === 'key'" class="field">
        <span class="label">私钥文件</span>
        <div class="key-row">
          <input
            v-model="form.keyPath"
            class="input"
            placeholder="C:\Users\you\.ssh\id_ed25519"
            spellcheck="false"
          />
          <button class="pick" title="选择私钥文件" @click="pickKey('host')">
            <FolderOpen :size="13" :stroke-width="1.5" />
          </button>
          <button
            class="pick"
            :disabled="keyBusy"
            title="在应用密钥目录生成一把 ed25519 密钥"
            @click="generateKey"
          >
            <KeyRound :size="13" :stroke-width="1.5" />
          </button>
        </div>
      </label>

      <div v-if="form.authType === 'key' && keyInfo" class="key-preview">
        <span class="fp mono ellipsis" :title="keyInfo.privatePath">{{ keyInfo.fingerprint }}</span>
        <button class="mini" @click="copyPublicKey">
          <component :is="keyCopied ? Check : Copy" :size="11" :stroke-width="1.5" />
          {{ keyCopied ? "已复制" : "复制公钥" }}
        </button>
      </div>

      <label v-if="form.authType !== 'agent'" class="check">
        <input v-model="form.savePassword" type="checkbox" />
        <span v-if="form.authType === 'password'">记住密码（存入系统凭据库，连接成功后写入）</span>
        <span v-else>记住登录密码（两步认证的第二因子，连接成功后写入系统凭据库）</span>
      </label>

      <label class="check">
        <input v-model="form.forwardAgent" type="checkbox" />
        <span>转发 ssh-agent（ForwardAgent）：远端可直接用本机 agent 里的密钥</span>
      </label>

      <label class="check">
        <input v-model="form.autoLog" type="checkbox" />
        <span>自动记录终端输出（原始字节落盘，含颜色）</span>
      </label>

      <p v-if="err" class="err">{{ err }}</p>
      <p class="note">
        <template v-if="form.authType === 'password'">
          不勾选则每次连接都要输入密码。勾选后密码交给 Windows 凭据管理器托管，不会写进
          sessions.json。
        </template>
        <template v-else-if="form.authType === 'key'">
          私钥口令（如果有）在连接时输入，勾选钥匙按钮可交给系统凭据库托管。钥匙按钮会 生成一把
          ed25519 到应用密钥目录；公钥可在上方直接复制，或到「设置 → 密钥」里
          查看并部署到远端。服务器若要求「公钥 + 密码」两步认证，连接栏里另有密码框 填第二因子。
        </template>
        <template v-else> 私钥和口令都由 agent 保管，应用里不留任何私钥副本。 </template>
        自动记录会把每次连接的终端输出写成 logs 目录下的一个文件，可在「设置 → 数据」里设保留份数。
      </p>
    </div>

    <div class="dlg-foot">
      <button class="btn-ghost" @click="close">取消</button>
      <button class="btn-primary" :disabled="busy" @click="submit">
        {{ busy ? "保存中…" : "保存" }}
      </button>
    </div>
  </ModalDialog>
</template>

<style scoped>
/* 外壳（遮罩、卡片、Esc、焦点圈定）走 components/common/ModalDialog.vue，这里只留内部布局 */
.dlg-head {
  display: flex;
  align-items: center;
  height: 48px;
  padding: 0 14px 0 var(--pad-dialog-x);
  border-bottom: 1px solid var(--c-border-subtle);
}
.dlg-title {
  flex: 1 1 auto;
  font-size: var(--fs-15);
  font-weight: 600;
  letter-spacing: 0.01em;
}
.close {
  width: 26px;
  height: 26px;
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--r-sm);
  color: var(--c-text-tertiary);
  transition:
    background var(--dur-fast),
    color var(--dur-fast);
}
.close:hover {
  background: var(--c-bg-hover);
  color: var(--c-text-primary);
}

/* 字段之间的纵向节奏：12px 的行距 + 6px 的标签间距，四个主题完全一致，
   变的只有颜色，所以来回切主题不会出现"某套看着更挤"的感觉 */
.dlg-body {
  padding: 18px var(--pad-dialog-x) 20px;
  display: flex;
  flex-direction: column;
  gap: var(--s-3);
  /* 上限在卡片上（ModalDialog 的 max-height），这里吃掉剩余高度并滚动；
     min-height:0 缺了 flex 子项不会缩 */
  flex: 1 1 auto;
  min-height: 0;
  overflow-y: auto;
}
.row {
  display: flex;
  gap: var(--s-2);
}
.grow {
  flex: 1 1 auto;
}
.port {
  flex: 0 0 96px;
}
.field {
  display: flex;
  flex-direction: column;
  gap: 6px;
  min-width: 0;
}
.label {
  font-size: var(--fs-11);
  color: var(--c-text-secondary);
}
.input {
  height: 32px;
  width: 100%;
  padding: 0 10px;
  border: 1px solid var(--c-field-border);
  border-radius: var(--r-md);
  background: var(--c-field-bg);
  font-size: var(--fs-13);
  outline: none;
  transition:
    border-color var(--dur-fast),
    background var(--dur-fast),
    box-shadow var(--dur-fast);
}
.input::placeholder {
  color: var(--c-text-tertiary);
  opacity: 0.75;
}
.input:hover {
  border-color: var(--c-text-disabled);
}
.input:focus {
  border-color: var(--c-accent);
  background: var(--c-field-bg-focus);
  box-shadow: 0 0 0 3px color-mix(in srgb, var(--c-accent) 16%, transparent);
}
.err {
  margin: 0;
  padding: 6px 10px;
  border-radius: var(--r-sm);
  background: var(--c-danger-soft);
  font-size: var(--fs-12);
  color: var(--c-danger);
}
.note {
  margin: 2px 0 0;
  font-size: var(--fs-11);
  line-height: 1.65;
  color: var(--c-text-tertiary);
}
.check {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: var(--fs-12);
  color: var(--c-text-secondary);
  cursor: pointer;
  user-select: none;
}
.check input {
  width: 14px;
  height: 14px;
  margin: 0;
  accent-color: var(--c-accent);
  cursor: pointer;
}

/* 认证方式分段控件：与新建连接弹窗里的形态保持一致 */
.seg {
  display: flex;
  gap: 3px;
  padding: 3px;
  border-radius: var(--r-md);
  background: var(--c-field-bg);
  border: 1px solid var(--c-field-border);
}
.seg button {
  flex: 1 1 0;
  height: 26px;
  border-radius: var(--r-sm);
  font-size: var(--fs-12);
  color: var(--c-text-secondary);
  transition:
    background var(--dur-fast),
    color var(--dur-fast);
}
.seg button:hover {
  color: var(--c-text-primary);
}
/* 选中态用强调色淡底 + 强调色字：深色主题下比"白底+投影"更清楚，也不抢输入框的注意力 */
.seg button.on {
  background: var(--c-accent-soft);
  color: var(--c-accent);
  font-weight: 500;
  box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--c-accent) 22%, transparent);
}
.key-row {
  display: flex;
  gap: 6px;
}

/* 私钥指纹预览：一行小字，不占整块版面 */
.key-preview {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-top: -2px;
  padding: 0 2px;
}
.key-preview .fp {
  flex: 1 1 auto;
  min-width: 0;
  font-size: 10.5px;
  color: var(--c-text-tertiary);
}
.key-preview .mini {
  display: inline-flex;
  flex: 0 0 auto;
  align-items: center;
  gap: 4px;
  height: 22px;
  padding: 0 7px;
  border: 1px solid var(--c-border-subtle);
  border-radius: 5px;
  font-size: 10.5px;
  color: var(--c-text-secondary);
  transition:
    border-color var(--dur-fast),
    color var(--dur-fast),
    background var(--dur-fast);
}
.key-preview .mini:hover {
  border-color: var(--c-accent);
  color: var(--c-accent);
  background: var(--c-accent-soft);
}

/* 连接途径：默认收起，展开后与其它字段同宽 */
.adv {
  border: 1px solid var(--c-field-border);
  border-radius: var(--r-md);
  background: var(--c-field-bg);
  padding: 0 10px;
  transition: border-color var(--dur-fast);
}
.adv:hover {
  border-color: var(--c-text-disabled);
}
.adv summary {
  display: flex;
  align-items: center;
  gap: 6px;
  height: 34px;
  font-size: var(--fs-12);
  color: var(--c-text-secondary);
  cursor: pointer;
  list-style: none;
}
.adv summary::-webkit-details-marker {
  display: none;
}
.adv-arrow {
  color: var(--c-text-tertiary);
  transition: transform var(--dur-fast);
}
.adv[open] .adv-arrow {
  transform: rotate(90deg);
}
.adv-state {
  margin-left: auto;
  font-size: var(--fs-11);
  color: var(--c-text-tertiary);
}
.adv-body {
  display: flex;
  flex-direction: column;
  gap: var(--s-3);
  padding: 2px 0 12px;
}

/* 跳板链：每一跳是一张浅底小卡，序号在左，路径一目了然 */
.hop {
  display: flex;
  flex-direction: column;
  gap: var(--s-2);
  padding: 8px 10px 10px;
  border: 1px solid var(--c-border-subtle);
  border-radius: var(--r-md);
  background: var(--c-bg-subtle);
}
.hop-head {
  display: flex;
  align-items: center;
  gap: 6px;
}
.hop-idx {
  width: 16px;
  height: 16px;
  border-radius: 50%;
  display: flex;
  align-items: center;
  justify-content: center;
  font-size: 10px;
  font-weight: 600;
  color: var(--c-on-accent);
  background: var(--c-accent);
}
.hop-name {
  font-size: var(--fs-11);
  font-weight: 600;
  color: var(--c-text-secondary);
}
.hop-name em {
  margin-left: 6px;
  font-style: normal;
  font-weight: 400;
  color: var(--c-text-tertiary);
}
.hop-del {
  margin-left: auto;
  width: 20px;
  height: 20px;
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--r-xs);
  color: var(--c-text-tertiary);
}
.hop-del:hover {
  background: var(--c-danger-soft);
  color: var(--c-danger);
}
.hop-add {
  align-self: flex-start;
  display: inline-flex;
  align-items: center;
  gap: 4px;
  height: 28px;
  padding: 0 10px;
  border: 1px dashed var(--c-field-border);
  border-radius: var(--r-md);
  font-size: var(--fs-11);
  color: var(--c-text-secondary);
}
.hop-add:hover {
  border-color: var(--c-accent);
  color: var(--c-accent);
}
.pick {
  flex: 0 0 auto;
  width: 32px;
  height: 32px;
  display: flex;
  align-items: center;
  justify-content: center;
  border: 1px solid var(--c-field-border);
  border-radius: var(--r-md);
  background: var(--c-field-bg);
  color: var(--c-text-secondary);
  transition:
    border-color var(--dur-fast),
    color var(--dur-fast),
    background var(--dur-fast);
}
.pick:hover {
  border-color: var(--c-accent);
  color: var(--c-accent);
  background: var(--c-accent-soft);
}
.pick:disabled {
  cursor: not-allowed;
  opacity: 0.55;
}

.dlg-foot {
  display: flex;
  justify-content: flex-end;
  gap: var(--s-2);
  padding: 12px var(--pad-dialog-x);
  border-top: 1px solid var(--c-border-subtle);
  background: var(--c-bg-subtle);
  /* 滚动只发生在 body 里，按钮条自身不参与压缩 */
  flex: 0 0 auto;
}
.btn-ghost,
.btn-primary {
  height: 32px;
  min-width: 76px;
  padding: 0 16px;
  border-radius: var(--r-md);
  font-size: var(--fs-13);
  transition:
    background var(--dur-fast),
    border-color var(--dur-fast),
    color var(--dur-fast);
}
.btn-ghost {
  border: 1px solid var(--c-field-border);
  color: var(--c-text-secondary);
  background: transparent;
}
.btn-ghost:hover {
  background: var(--c-bg-hover);
  color: var(--c-text-primary);
}
.btn-primary {
  background: var(--c-accent);
  color: var(--c-on-accent);
  font-weight: 500;
  box-shadow: 0 1px 2px rgba(0, 0, 0, 0.18);
}
.btn-primary:hover:not(:disabled) {
  background: var(--c-accent-hover);
}
.btn-primary:disabled {
  opacity: 0.6;
  cursor: not-allowed;
}
</style>
