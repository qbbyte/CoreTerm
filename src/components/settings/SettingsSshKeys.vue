<script setup lang="ts">
/**
 * 设置 · 密钥：应用托管的 SSH 密钥。
 *
 * 只展示与复制公钥，私钥内容不出后端；生成的密钥落在应用数据目录的 `keys/` 下，
 * 用「私钥认证」的会话可以直接选这里的文件。
 *
 * 部署按钮写的是已连接主机的 `~/.ssh/authorized_keys`：先随便用密码或已有私钥
 * 连上目标机器，再回来点一下，之后就能改用新密钥登录。
 */

import { computed, onMounted, ref } from "vue";
import {
  Check,
  Copy,
  Eye,
  EyeOff,
  FolderOpen,
  KeyRound,
  Pencil,
  Plus,
  ShieldCheck,
  Trash2,
  Upload,
} from "lucide-vue-next";
import { open } from "@tauri-apps/plugin-dialog";
import { store, upsertSession } from "../../store";
import {
  sshKeyDelete,
  sshKeyDeploy,
  sshKeyGenerate,
  sshKeyInspect,
  sshKeyList,
  sshKeyRename,
} from "../../api/key";
import type { SshKeyInfo } from "../../types";
import { isImeEnter } from "../../utils/keyboard";
import { errText } from "../../utils/error";

const keys = ref<SshKeyInfo[]>([]);
const loading = ref(true);
const loadErr = ref("");

const newName = ref("id_ed25519");
const generating = ref(false);
const genErr = ref("");

/** 展开查看完整公钥的密钥名（同时只展开一把） */
const expanded = ref("");
const copied = ref("");

/** 通过「浏览」选进来的外部私钥：只读展示，不复制进应用目录 */
const browsed = ref<SshKeyInfo | null>(null);
const browseErr = ref("");
/** 正在重命名的密钥名与输入值 */
const renaming = ref("");
const renameTo = ref("");
const renameErr = ref("");
/** 等待二次确认的删除目标；点一次变「确认删除」，3 秒后复原 */
const confirming = ref("");
let confirmTimer: number | null = null;

/** 列表 = 托管目录里的密钥 + 浏览进来的那一把（同一路径不重复） */
const allKeys = computed(() => {
  const list = keys.value.slice();
  const extra = browsed.value;
  if (extra && !list.some((k) => k.privatePath === extra.privatePath)) {
    list.push(extra);
  }
  return list;
});

const selected = ref("");
const target = ref("");
const deploying = ref(false);
const deployMsg = ref("");
const deployErr = ref("");
/** 刚部署成功的目标：记下标签 id，方便顺手把会话改成私钥登录 */
const deployed = ref<{ tabId: string; name: string; keyPath: string } | null>(null);
const switching = ref(false);

/** 已连上的主机：部署只能写进一条活着的会话 */
const online = computed(() =>
  store.tabs
    .map((t) => ({ tabId: t.id, name: t.name, sessionId: store.conns[t.id]?.sessionId ?? "" }))
    .filter((x) => x.sessionId)
);

/** 选择框没有显式选择时默认第一台，避免用户还要多点一次 */
const effectiveTarget = computed(() => target.value || online.value[0]?.sessionId || "");
const current = computed(() => allKeys.value.find((k) => k.name === selected.value));

async function reload() {
  loading.value = true;
  loadErr.value = "";
  try {
    keys.value = await sshKeyList();
    const names = allKeys.value.map((k) => k.name);
    if (!names.includes(selected.value)) {
      selected.value = names[0] ?? "";
    }
  } catch (e) {
    loadErr.value = errText(e, "读取密钥目录失败");
  } finally {
    loading.value = false;
  }
}

onMounted(reload);

async function generate() {
  if (generating.value) return;
  generating.value = true;
  genErr.value = "";
  try {
    const info = await sshKeyGenerate(newName.value.trim());
    await reload();
    selected.value = info.name;
    expanded.value = info.name;
    // 新的名字往后顺延，连点两次不会撞到已存在的文件
    newName.value = `${info.name}_${keys.value.length + 1}`;
  } catch (e) {
    genErr.value = errText(e, "生成密钥失败");
  } finally {
    generating.value = false;
  }
}

async function copy(text: string, label: string) {
  try {
    await navigator.clipboard.writeText(text);
    copied.value = label;
    setTimeout(() => (copied.value = ""), 1200);
  } catch {
    copied.value = "";
  }
}

/** 浏览任意位置的已有私钥：只读取公钥与指纹，不搬动文件 */
async function browse() {
  browseErr.value = "";
  const picked = await open({
    multiple: false,
    directory: false,
    title: "选择已有私钥",
  });
  if (typeof picked !== "string") return;
  try {
    const info = await sshKeyInspect(picked);
    browsed.value = info;
    selected.value = info.name;
    expanded.value = "";
  } catch (e) {
    browseErr.value = errText(e, "读取私钥失败");
  }
}

function clearBrowse() {
  browsed.value = null;
  const names = keys.value.map((k) => k.name);
  if (!names.includes(selected.value)) selected.value = names[0] ?? "";
}

function startRename(key: SshKeyInfo) {
  renaming.value = key.name;
  renameTo.value = key.name;
  renameErr.value = "";
  confirming.value = "";
}

function onRenameEnter(e: KeyboardEvent) {
  if (isImeEnter(e)) return;
  void submitRename();
}

async function submitRename() {
  const from = renaming.value;
  const to = renameTo.value.trim();
  if (!from) return;
  if (!to || to === from) {
    renaming.value = "";
    return;
  }
  renameErr.value = "";
  try {
    keys.value = await sshKeyRename(from, to);
    selected.value = to;
    renaming.value = "";
  } catch (e) {
    renameErr.value = errText(e, "重命名失败");
  }
}

/** 删除：先点一次进入确认态，再点一次才真正删除 */
async function remove(key: SshKeyInfo) {
  if (confirming.value !== key.name) {
    confirming.value = key.name;
    renameErr.value = "";
    if (confirmTimer) window.clearTimeout(confirmTimer);
    confirmTimer = window.setTimeout(() => (confirming.value = ""), 3000);
    return;
  }
  confirming.value = "";
  if (confirmTimer) window.clearTimeout(confirmTimer);
  try {
    keys.value = await sshKeyDelete(key.name);
    if (browsed.value?.privatePath === key.privatePath) browsed.value = null;
    if (selected.value === key.name) selected.value = keys.value[0]?.name ?? "";
  } catch (e) {
    renameErr.value = errText(e, "删除失败");
  }
}

async function deploy() {
  const key = current.value;
  const sid = effectiveTarget.value;
  if (!key || !sid || deploying.value) return;
  deploying.value = true;
  deployMsg.value = "";
  deployErr.value = "";
  deployed.value = null;
  try {
    deployMsg.value = await sshKeyDeploy(sid, key.privatePath);
    const host = online.value.find((x) => x.sessionId === sid);
    if (host) {
      deployed.value = { tabId: host.tabId, name: host.name, keyPath: key.privatePath };
    }
  } catch (e) {
    deployErr.value = errText(e, "部署公钥失败");
  } finally {
    deploying.value = false;
  }
}

/**
 * 部署成功后的一步：把这台会话的认证方式改成私钥。
 *
 * 只改配置、不断开现有连接 —— 万一公钥还没生效，用户可以先用当前会话救回来。
 */
async function switchToKey() {
  const d = deployed.value;
  if (!d || switching.value) return;
  const meta = store.sessions.find((s) => s.id === d.tabId);
  if (!meta) {
    deployErr.value = "这是快速连接的临时会话：先保存到主机库，再改成私钥登录";
    return;
  }
  switching.value = true;
  try {
    await upsertSession({ ...meta, authType: "key", keyPath: d.keyPath });
    deployMsg.value = `已把「${d.name}」改成私钥登录，断开重连后生效`;
    deployed.value = null;
  } catch (e) {
    deployErr.value = errText(e, "修改会话失败");
  } finally {
    switching.value = false;
  }
}
</script>

<template>
  <div class="sec">我的密钥</div>
  <div class="card">
    <p v-if="loading" class="row-empty">正在读取…</p>
    <p v-else-if="loadErr" class="row-empty err-text">{{ loadErr }}</p>
    <p v-else-if="!allKeys.length" class="row-empty">
      还没有密钥。下方生成一把，或用「查看已有密钥」选择系统 ~/.ssh 里的私钥。
    </p>
    <div v-for="k in allKeys" :key="k.privatePath" class="key">
      <div class="key-head">
        <span class="sico">
          <KeyRound :size="12" :stroke-width="1.5" />
        </span>
        <button class="key-name" :title="k.privatePath" @click="selected = k.name">
          <span>{{ k.name }}</span>
          <em v-if="selected === k.name">当前</em>
          <em v-if="!k.managed" class="ext">外部文件</em>
        </button>
        <span class="fp mono">{{ k.fingerprint }}</span>
      </div>
      <pre v-if="expanded === k.name" class="pubkey mono">{{ k.publicKey }}</pre>
      <div v-if="renaming === k.name" class="rename-row">
        <input
          v-model="renameTo"
          class="kinput"
          spellcheck="false"
          placeholder="新名称"
          @keydown.enter="onRenameEnter"
        />
        <button class="act" @click="submitRename">保存</button>
        <button class="act" @click="renaming = ''">取消</button>
      </div>
      <div class="key-acts">
        <button class="act" @click="expanded = expanded === k.name ? '' : k.name">
          <component :is="expanded === k.name ? EyeOff : Eye" :size="12" :stroke-width="1.5" />
          {{ expanded === k.name ? "收起" : "查看公钥" }}
        </button>
        <button class="act" @click="copy(k.publicKey, k.name)">
          <component :is="copied === k.name ? Check : Copy" :size="12" :stroke-width="1.5" />
          {{ copied === k.name ? "已复制" : "复制公钥" }}
        </button>
        <button class="act" :disabled="selected === k.name" @click="selected = k.name">
          <ShieldCheck :size="12" :stroke-width="1.5" />
          {{ selected === k.name ? "待部署" : "选它部署" }}
        </button>
        <template v-if="k.managed">
          <button class="act" @click="startRename(k)">
            <Pencil :size="12" :stroke-width="1.5" />
            重命名
          </button>
          <button
            class="act"
            :class="{ 'act-danger': confirming === k.name }"
            @click="remove(k)"
          >
            <Trash2 :size="12" :stroke-width="1.5" />
            {{ confirming === k.name ? "确认删除" : "删除" }}
          </button>
        </template>
      </div>
    </div>
    <p v-if="renameErr" class="row-empty err-text">{{ renameErr }}</p>
  </div>

  <p class="note">
    私钥只存在应用的密钥目录里，界面只暴露公钥。改用密钥登录前，先把公钥写进远端
    <span class="mono">~/.ssh/authorized_keys</span>。重命名 / 删除只影响应用托管的
    文件：已有会话里存的是绝对路径，改名或删除后需要重新选一次私钥。
  </p>

  <div class="sec">查看已有密钥</div>
  <div class="card">
    <div class="gen">
      <input
        :value="browsed?.privatePath ?? ''"
        class="kinput"
        readonly
        placeholder="选择 ~/.ssh 或任意位置的私钥（只读取公钥，不复制文件）"
      />
      <button class="primary" @click="browse">
        <FolderOpen :size="12" :stroke-width="1.5" />
        选择文件
      </button>
      <button v-if="browsed" class="act browse-close" @click="clearBrowse">关闭</button>
    </div>
    <p v-if="browseErr" class="row-empty err-text">{{ browseErr }}</p>
    <p v-else-if="browsed" class="row-empty">
      已载入外部密钥，可在上方列表里查看公钥、复制或部署；文件不会被移动或复制。
    </p>
  </div>

  <div class="sec">生成新密钥</div>
  <div class="card">
    <div class="gen">
      <input
        v-model="newName"
        class="kinput"
        placeholder="id_ed25519"
        spellcheck="false"
        @keyup.enter="generate"
      />
      <button class="primary" :disabled="generating" @click="generate">
        <Plus :size="12" :stroke-width="1.5" />
        {{ generating ? "生成中…" : "生成 ed25519" }}
      </button>
    </div>
    <p v-if="genErr" class="row-empty err-text">{{ genErr }}</p>
  </div>

  <p class="note">生成的私钥不设口令；需要口令保护的密钥请用 ssh-keygen 生成后在选择文件里指定。</p>

  <div class="sec">部署到主机</div>
  <div class="card">
    <div class="gen">
      <select
        class="kinput"
        :value="effectiveTarget"
        :disabled="!online.length"
        @change="target = ($event.target as HTMLSelectElement).value"
      >
        <option v-if="!online.length" value="">暂无已连接的主机</option>
        <option v-for="h in online" :key="h.sessionId" :value="h.sessionId">{{ h.name }}</option>
      </select>
      <button
        class="primary"
        :disabled="!current || !effectiveTarget || deploying"
        @click="deploy"
      >
        <Upload :size="12" :stroke-width="1.5" />
        {{ deploying ? "写入中…" : "写入 authorized_keys" }}
      </button>
    </div>
    <p v-if="current" class="row-empty">
      将部署 <span class="mono">{{ current.name }}</span> 的公钥；目标须已在终端里连上。
    </p>
    <p v-if="deployMsg" class="row-empty ok-text">{{ deployMsg }}</p>
    <div v-if="deployed" class="row-empty switch-row">
      <span>接下来可以把「{{ deployed.name }}」改成私钥登录（下次连接生效）：</span>
      <button class="act" :disabled="switching" @click="switchToKey">
        <KeyRound :size="12" :stroke-width="1.5" />
        {{ switching ? "修改中…" : "改为私钥认证" }}
      </button>
    </div>
    <p v-if="deployErr" class="row-empty err-text">{{ deployErr }}</p>
  </div>

  <p class="note">
    写入是幂等的：同一把公钥重复部署不会追加第二行。Linux / macOS 上操作远端
    <span class="mono">~/.ssh</span>（目录 700、文件 600）；Windows 远端自动识别默认
    shell，写进 <span class="mono">%USERPROFILE%\.ssh\authorized_keys</span>
    （cmd 与 PowerShell 都支持）。不改动已有的其它公钥。
  </p>
</template>

<style scoped>
/* 复用 settings.css 的 .sec / .card / .sico / .note / .mono，只补密钥页自己的排布 */
.row-empty {
  margin: 0;
  padding: 12px;
  font-size: 11.5px;
  line-height: 1.65;
  color: var(--c-text-tertiary);
}
.err-text {
  color: var(--c-danger);
}
.ok-text {
  color: var(--c-success);
}
.key {
  padding: 10px 12px 12px;
}
.key + .key {
  border-top: 1px solid var(--c-bg-hover);
}
.key-head {
  display: flex;
  align-items: center;
  gap: 10px;
  min-width: 0;
}
.key-name {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
  font-size: 13px;
  color: var(--c-text-primary);
}
.key-name em {
  padding: 1px 5px;
  border-radius: 4px;
  background: var(--c-accent-soft);
  font-style: normal;
  font-size: 10px;
  color: var(--c-accent);
}
/* 外部密钥（不在托管目录）：中性底色，别和「当前」抢注意力 */
.key-name em.ext {
  background: var(--c-bg-subtle);
  color: var(--c-text-tertiary);
}
.fp {
  margin-left: auto;
  max-width: 44%;
  overflow: hidden;
  font-size: 11px;
  color: var(--c-text-tertiary);
  text-overflow: ellipsis;
  white-space: nowrap;
}
.pubkey {
  margin: 8px 0 0;
  padding: 7px 9px;
  border-radius: 6px;
  background: var(--c-bg-subtle);
  font-size: 11px;
  line-height: 1.55;
  color: var(--c-text-secondary);
  white-space: pre-wrap;
  word-break: break-all;
  user-select: text;
}
.key-acts {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
  margin-top: 8px;
}
/* 重命名行：输入框与保存 / 取消同一行 */
.rename-row {
  display: flex;
  gap: 6px;
  margin-top: 8px;
}
.rename-row .kinput {
  flex: 1 1 auto;
  height: 26px;
}
/* 删除的确认态：换成危险色，提醒这一下会真的删文件 */
.act.act-danger {
  border-color: var(--c-danger);
  background: var(--c-danger-soft);
  color: var(--c-danger);
}
.browse-close {
  flex: 0 0 auto;
  height: 30px;
  padding: 0 10px;
}
/* 部署成功后的「改为私钥认证」提示：一行文字 + 按钮，跟卡片内其它提示对齐 */
.switch-row {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}
.switch-row span {
  flex: 1 1 180px;
  min-width: 0;
  font-size: 11.5px;
  line-height: 1.6;
  color: var(--c-text-secondary);
}
.act {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  height: 24px;
  padding: 0 8px;
  border: 1px solid var(--c-border-subtle);
  border-radius: 6px;
  font-size: 11px;
  color: var(--c-text-secondary);
  transition:
    border-color var(--dur-fast),
    color var(--dur-fast),
    background var(--dur-fast);
}
.act:hover:not(:disabled) {
  border-color: var(--c-accent);
  color: var(--c-accent);
  background: var(--c-accent-soft);
}
.act:disabled {
  cursor: default;
  opacity: 0.55;
}

.gen {
  display: flex;
  gap: 8px;
  padding: 12px;
}
.kinput {
  flex: 1 1 auto;
  min-width: 0;
  height: 30px;
  padding: 0 10px;
  border: 1px solid var(--c-field-border);
  border-radius: 7px;
  background: var(--c-field-bg);
  font-size: 12.5px;
  color: var(--c-text-primary);
  outline: none;
}
.kinput:focus {
  border-color: var(--c-accent);
}
.kinput:disabled {
  opacity: 0.6;
  cursor: not-allowed;
}
.primary {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  height: 30px;
  padding: 0 12px;
  flex: 0 0 auto;
  border-radius: 7px;
  background: var(--c-accent);
  font-size: 12.5px;
  color: var(--c-on-accent);
}
.primary:hover:not(:disabled) {
  background: var(--c-accent-hover);
}
.primary:disabled {
  cursor: not-allowed;
  opacity: 0.55;
}
</style>
