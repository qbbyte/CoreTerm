<script setup lang="ts">
/**
 * 设置 · 数据：本地文件位置、已保存的密码。
 *
 * 路径来自 Rust 侧（各平台实际落盘位置不同，前端猜不出来），
 * 所以进入页面时现取一次；取不到就显示「不可用」而不是留空。
 */

import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { getVersion } from "@tauri-apps/api/app";
import type { Update } from "@tauri-apps/plugin-updater";
import {
  Bell,
  Check,
  Copy,
  Download,
  FileKey2,
  FileText,
  FolderOpen,
  Gauge,
  Info,
  KeyRound,
  Monitor,
  RefreshCw,
  ScrollText,
  Trash2,
  Upload,
} from "lucide-vue-next";
import ConfirmDialog from "../common/ConfirmDialog.vue";
import {
  clearAllCredentials,
  clearSessionLogs,
  pruneSessionLogs,
  setAutoLogDefault,
  setCloseToTray,
  setLogKeep,
  setNotifyTransfers,
  setTransferLimit,
  setVerifyTransfers,
  store,
} from "../../store";
import { sessionsPath as sessionsPathApi } from "../../api/session";
import { knownHostsPath } from "../../api/ssh";
import {
  sessionLogsDir,
  sessionLogsOpen,
  sessionLogsStats,
  type LogStats,
} from "../../api/sessionlog";
import { checkForUpdate, discardUpdate, installUpdate } from "../../api/updater";
import { humanBytes } from "../../utils/bytes";
import { errText } from "../../utils/error";

/** 「最多保留 N 份」下拉的可选项；0 = 不限制（默认，与旧版行为一致） */
const KEEP_CHOICES = [
  { value: 0, label: "不限制" },
  { value: 50, label: "50 份" },
  { value: 100, label: "100 份" },
  { value: 200, label: "200 份" },
  { value: 500, label: "500 份" },
];

/** 全局限速下拉可选项（字节/秒）；0 = 不限速 */
const LIMIT_CHOICES = [
  { value: 0, label: "不限速" },
  { value: 512 * 1024, label: "512 KB/s" },
  { value: 1024 * 1024, label: "1 MB/s" },
  { value: 2 * 1024 * 1024, label: "2 MB/s" },
  { value: 5 * 1024 * 1024, label: "5 MB/s" },
];
/** 手改过 localStorage 存了自定义值时也把它显示在下拉里，避免选中项空白 */
const limitChoices = computed(() => {
  const cur = store.ui.transferLimit;
  if (cur === 0 || LIMIT_CHOICES.some((o) => o.value === cur)) return LIMIT_CHOICES;
  return [...LIMIT_CHOICES, { value: cur, label: `${Math.round(cur / 1024)} KB/s` }];
});

function changeTransferLimit(e: Event) {
  void setTransferLimit(Number((e.target as HTMLSelectElement).value));
}

const sessionsPath = ref("—");
const knownPath = ref("—");
const logsPath = ref("—");
const copied = ref("");
const cleared = ref(false);

// ---------------------------------------------------------------- 会话日志清理
/** 日志目录当前占用（进入页面、每次清理后刷新） */
const logStats = ref<LogStats>({ count: 0, bytes: 0 });
/** 操作结果的一句话反馈，显示在「立即清理」那一行，过几秒自动消失 */
const logMsg = ref("");
let logMsgTimer: number | null = null;
/** 每隔几秒悄悄刷新一次占用：后台标签可能还在录制，数字不该一直停在打开页面的那一刻 */
const LOG_STATS_POLL_MS = 5000;
let logStatsTimer: number | null = null;
const confirmClearLogs = ref(false);

function flashLogMsg(text: string) {
  logMsg.value = text;
  if (logMsgTimer !== null) window.clearTimeout(logMsgTimer);
  logMsgTimer = window.setTimeout(() => (logMsg.value = ""), 2000);
}

async function refreshLogStats() {
  try {
    logStats.value = await sessionLogsStats();
  } catch {
    // 取不到就保留上一次的数字，不清零
  }
}

/** 改保留上限：立即按新上限清一次旧文件 */
async function changeLogKeep(e: Event) {
  const keep = Number((e.target as HTMLSelectElement).value);
  const deleted = await setLogKeep(keep);
  await refreshLogStats();
  if (keep === 0) flashLogMsg("已取消限制");
  else flashLogMsg(deleted ? `已清理 ${deleted} 份旧日志` : "已按新上限检查");
}

async function pruneNow() {
  const deleted = await pruneSessionLogs();
  await refreshLogStats();
  flashLogMsg(deleted ? `已清理 ${deleted} 份旧日志` : "没有需要清理的日志");
}

async function clearLogs() {
  confirmClearLogs.value = false;
  const deleted = await clearSessionLogs();
  await refreshLogStats();
  flashLogMsg(deleted ? `已清空 ${deleted} 份日志` : "没有可清理的历史日志");
}

async function openLogsDir() {
  try {
    await sessionLogsOpen();
  } catch (e) {
    flashLogMsg(errText(e, "打开目录失败"));
  }
}

const savedCount = computed(() => store.sessions.filter((s) => s.savePassword).length);

onMounted(async () => {
  try {
    sessionsPath.value = await sessionsPathApi();
  } catch {
    sessionsPath.value = "不可用";
  }
  try {
    knownPath.value = await knownHostsPath();
  } catch {
    knownPath.value = "不可用";
  }
  try {
    logsPath.value = await sessionLogsDir();
  } catch {
    logsPath.value = "不可用";
  }
  void refreshLogStats();
  // 录制中的日志仍会增长：页面停留期间定时刷新，离开时在 onBeforeUnmount 里收掉
  logStatsTimer = window.setInterval(() => void refreshLogStats(), LOG_STATS_POLL_MS);
});

// ---------------------------------------------------------------- 关于 / 更新
const version = ref("0.1.0");
type UpdState = "idle" | "checking" | "latest" | "available" | "downloading" | "done" | "error";
const updState = ref<UpdState>("idle");
const updText = ref("");
const updVersion = ref("");
/** 检查结果持有 Rust 侧资源：装了或重新检查前要显式释放 */
let pendingUpdate: Update | null = null;

onMounted(async () => {
  version.value = await getVersion().catch(() => "0.1.0");
});

// 切走设置页会卸载本组件：没安装的检查结果要释放，否则 Rust 侧资源一直挂着
onBeforeUnmount(() => {
  if (pendingUpdate) void discardUpdate(pendingUpdate);
  if (logMsgTimer !== null) window.clearTimeout(logMsgTimer);
  if (logStatsTimer !== null) window.clearInterval(logStatsTimer);
});

async function checkNow() {
  if (updState.value === "checking" || updState.value === "downloading") return;
  if (pendingUpdate) {
    await discardUpdate(pendingUpdate);
    pendingUpdate = null;
  }
  updState.value = "checking";
  updText.value = "正在检查…";
  try {
    const { update } = await checkForUpdate();
    if (!update) {
      updState.value = "latest";
      updText.value = "已是最新版本";
      return;
    }
    pendingUpdate = update;
    updVersion.value = update.version;
    updState.value = "available";
    updText.value = `发现新版本 ${update.version}`;
  } catch (e) {
    updState.value = "error";
    updText.value = errText(e, "检查更新失败");
  }
}

async function installNow() {
  const u = pendingUpdate;
  if (!u) return;
  updState.value = "downloading";
  updText.value = "正在下载…";
  try {
    await installUpdate(u, ({ downloaded, total }) => {
      updText.value = total
        ? `正在下载 ${Math.min(100, Math.round((downloaded / total) * 100))}%`
        : "正在下载…";
    });
    pendingUpdate = null;
    updState.value = "done";
    updText.value = "已安装，重启 CoreTerm 后生效";
  } catch (e) {
    updState.value = "error";
    updText.value = errText(e, "安装更新失败");
  }
}

async function copy(label: string, text: string) {
  try {
    await navigator.clipboard.writeText(text);
    copied.value = label;
    setTimeout(() => (copied.value = ""), 1200);
  } catch {
    copied.value = "";
  }
}

async function clearCreds() {
  await clearAllCredentials();
  cleared.value = true;
  setTimeout(() => (cleared.value = false), 1500);
}
</script>

<template>
  <div class="sec">本地文件</div>
  <div class="card">
    <div class="pblock">
      <div class="pblock-head">
        <span class="sico">
          <FileText :size="12" :stroke-width="1.5" />
        </span>
        <span class="slabel">会话文件</span>
        <button class="mini-copy" title="复制路径" @click="copy('sessions', sessionsPath)">
          <component :is="copied === 'sessions' ? Check : Copy" :size="12" :stroke-width="1.5" />
        </button>
      </div>
      <div class="pval mono">{{ sessionsPath }}</div>
    </div>

    <div class="pblock">
      <div class="pblock-head">
        <span class="sico">
          <KeyRound :size="12" :stroke-width="1.5" />
        </span>
        <span class="slabel">主机密钥</span>
        <button class="mini-copy" title="复制路径" @click="copy('known', knownPath)">
          <component :is="copied === 'known' ? Check : Copy" :size="12" :stroke-width="1.5" />
        </button>
      </div>
      <div class="pval mono">{{ knownPath }}</div>
    </div>

    <div class="pblock">
      <div class="pblock-head">
        <span class="sico">
          <ScrollText :size="12" :stroke-width="1.5" />
        </span>
        <span class="slabel">会话日志</span>
        <button class="mini-copy" title="复制路径" @click="copy('logs', logsPath)">
          <component :is="copied === 'logs' ? Check : Copy" :size="12" :stroke-width="1.5" />
        </button>
      </div>
      <div class="pval mono">{{ logsPath }}</div>
    </div>
  </div>

  <div class="sec">终端日志</div>
  <div class="card">
    <div class="srow">
      <span class="sico">
        <ScrollText :size="12" :stroke-width="1.5" />
      </span>
      <span class="slabel">新会话默认记录</span>
      <span class="sval">{{ store.ui.autoLogDefault ? "连上即写盘" : "默认不记" }}</span>
      <button
        class="switch"
        :class="{ on: store.ui.autoLogDefault }"
        role="switch"
        :aria-checked="store.ui.autoLogDefault"
        title="只影响没有单独设置过的会话；已有的选择不会被改动"
        @click="setAutoLogDefault(!store.ui.autoLogDefault)"
      >
        <i></i>
      </button>
    </div>

    <label class="srow">
      <span class="sico">
        <ScrollText :size="12" :stroke-width="1.5" />
      </span>
      <span class="slabel">最多保留</span>
      <span class="sval tabular">{{ logStats.count }} 份 · {{ humanBytes(logStats.bytes) }}</span>
      <select class="select" :value="store.ui.logKeep" @change="changeLogKeep">
        <option v-for="o in KEEP_CHOICES" :key="o.value" :value="o.value">{{ o.label }}</option>
      </select>
    </label>

    <button class="srow" :disabled="!logStats.count" @click="pruneNow">
      <span class="sico">
        <RefreshCw :size="12" :stroke-width="1.5" />
      </span>
      <span class="slabel">立即清理旧日志</span>
      <span class="sval">{{ logMsg || "按上限删最旧的" }}</span>
    </button>

    <button class="srow" @click="openLogsDir">
      <span class="sico">
        <FolderOpen :size="12" :stroke-width="1.5" />
      </span>
      <span class="slabel">打开日志目录</span>
      <span class="sval">在文件管理器中查看</span>
    </button>

    <button class="srow" :disabled="!logStats.count" @click="confirmClearLogs = true">
      <span class="sico sico-danger">
        <Trash2 :size="12" :stroke-width="1.5" />
      </span>
      <span class="slabel sico-danger-text">清空历史日志</span>
      <span class="sval">正在录制的除外</span>
    </button>
  </div>

  <p class="note">
    <ScrollText :size="11" :stroke-width="1.6" class="note-ico" />
    开启后每次连接都会在日志目录下新建一个文件，内容是按原始字节写下的终端输出（含颜色），
    中断连接也不会覆盖上一次的文件。设了「最多保留」后，新建日志、启动应用或改上限时
    会按时间从旧到新删超出的部分，正在录制的文件不删；「不限制」与旧版行为一致。
  </p>

  <ConfirmDialog
    :open="confirmClearLogs"
    title="清空历史会话日志？"
    :detail="`将删除日志目录下的 ${logStats.count} 份文件（正在录制的除外），不可撤销。`"
    @confirm="clearLogs"
    @cancel="confirmClearLogs = false"
  />

  <div class="sec">文件传输</div>
  <div class="card">
    <label class="srow">
      <span class="sico">
        <Gauge :size="12" :stroke-width="1.5" />
      </span>
      <span class="slabel">全局限速</span>
      <span class="sval">{{ store.ui.transferLimit ? "上传下载共用" : "不限速" }}</span>
      <select class="select" :value="store.ui.transferLimit" @change="changeTransferLimit">
        <option v-for="o in limitChoices" :key="o.value" :value="o.value">{{ o.label }}</option>
      </select>
    </label>

    <div class="srow">
      <span class="sico">
        <Check :size="12" :stroke-width="1.5" />
      </span>
      <span class="slabel">完成后 SHA-256 校验</span>
      <span class="sval">{{ store.ui.verifyTransfers ? "逐文件回读比对" : "不校验" }}</span>
      <button
        class="switch"
        :class="{ on: store.ui.verifyTransfers }"
        role="switch"
        :aria-checked="store.ui.verifyTransfers"
        title="开启后每个文件提交完成会回读两侧做 SHA-256 比对，不一致判失败；目录续传也会先校验再跳过"
        @click="setVerifyTransfers(!store.ui.verifyTransfers)"
      >
        <i></i>
      </button>
    </div>
  </div>

  <p class="note">
    <Gauge :size="11" :stroke-width="1.6" class="note-ico" />
    上传与下载共用同一个速度上限，对所有正在进行的任务立即生效，暂停中的任务不占带宽； 1 KB/s 按
    1024 字节/秒计算。SHA-256
    校验默认关闭：开启后会额外读取两侧文件，大文件耗时约翻倍，但能确认落盘内容与源文件一致。
  </p>

  <div class="sec">窗口与通知</div>
  <div class="card">
    <div class="srow">
      <span class="sico">
        <Monitor :size="12" :stroke-width="1.5" />
      </span>
      <span class="slabel">关闭窗口时最小化到托盘</span>
      <span class="sval">{{ store.ui.closeToTray ? "后台继续运行" : "直接退出" }}</span>
      <button
        class="switch"
        :class="{ on: store.ui.closeToTray }"
        role="switch"
        :aria-checked="store.ui.closeToTray"
        title="开启后点关闭按钮会隐藏到系统托盘，右键托盘图标可退出"
        @click="setCloseToTray(!store.ui.closeToTray)"
      >
        <i></i>
      </button>
    </div>

    <div class="srow">
      <span class="sico">
        <Bell :size="12" :stroke-width="1.5" />
      </span>
      <span class="slabel">传输完成时系统通知</span>
      <span class="sval">目录、大文件与失败任务</span>
      <button
        class="switch"
        :class="{ on: store.ui.notifyTransfers }"
        role="switch"
        :aria-checked="store.ui.notifyTransfers"
        title="目录任务、16 MB 以上大文件以及失败任务结束时弹系统通知"
        @click="setNotifyTransfers(!store.ui.notifyTransfers)"
      >
        <i></i>
      </button>
    </div>
  </div>

  <p class="note">
    <Monitor :size="11" :stroke-width="1.6" class="note-ico" />
    托盘图标常驻，单击即可显示主窗口；开启「关闭窗口时最小化到托盘」后，后台传输不会因为点关闭而中断。
  </p>

  <div class="sec">凭据</div>
  <div class="card">
    <div class="srow">
      <span class="sico">
        <KeyRound :size="12" :stroke-width="1.5" />
      </span>
      <span class="slabel">已保存的凭据</span>
      <span class="sval tabular">{{ savedCount }} 个会话</span>
    </div>

    <button class="srow" :disabled="!savedCount" @click="clearCreds">
      <span class="sico sico-danger">
        <Trash2 :size="12" :stroke-width="1.5" />
      </span>
      <span class="slabel sico-danger-text">{{ cleared ? "已清除" : "全部清除" }}</span>
    </button>
  </div>

  <p class="note">
    密码与私钥口令默认不落盘，每次连接时输入。勾选过「记住密码」或「记住口令」的会存放
    在系统凭据库（Windows 凭据管理器 / macOS 钥匙串 / Linux Secret Service），按当前
    登录用户加密，不写进应用自己的文件；口令按私钥路径存，一把密钥在多个会话里共用一条。
  </p>

  <div class="sec">会话包</div>
  <div class="card">
    <button class="srow" @click="store.ui.bundleOpen = 'export'">
      <span class="sico">
        <Download :size="12" :stroke-width="1.5" />
      </span>
      <span class="slabel">导出会话包</span>
      <span class="sval">加密成一个文件</span>
    </button>
    <button class="srow" @click="store.ui.bundleOpen = 'import'">
      <span class="sico">
        <Upload :size="12" :stroke-width="1.5" />
      </span>
      <span class="slabel">导入会话包</span>
      <span class="sval">已存在的会跳过</span>
    </button>
  </div>

  <p class="note">
    <FileKey2 :size="11" :stroke-width="1.6" class="note-ico" />
    AES-256-GCM 加密，密钥由口令经 PBKDF2-SHA256（21 万轮）派生。分组结构原样保留，
    可选连密码一起带走；口令丢了打不开，这是有意的。
  </p>

  <div class="sec">关于</div>
  <div class="card">
    <div class="srow">
      <span class="sico">
        <Info :size="12" :stroke-width="1.5" />
      </span>
      <span class="slabel">CoreTerm</span>
      <span class="sval tabular">v{{ version }}</span>
    </div>
    <button
      class="srow"
      :disabled="updState === 'checking' || updState === 'downloading'"
      @click="checkNow"
    >
      <span class="sico">
        <RefreshCw :size="12" :stroke-width="1.5" />
      </span>
      <span class="slabel">{{ updState === "checking" ? "正在检查…" : "检查更新" }}</span>
      <span class="sval">{{ updText }}</span>
    </button>
    <button v-if="updState === 'available'" class="srow" @click="installNow">
      <span class="sico">
        <Download :size="12" :stroke-width="1.5" />
      </span>
      <span class="slabel">下载并安装 {{ updVersion }}</span>
      <span class="sval">装完重启生效</span>
    </button>
  </div>

  <p class="note">
    <Info :size="11" :stroke-width="1.6" class="note-ico" />
    更新包从 GitHub Releases 的 latest.json 读取，下载后先用内置公钥校验签名，校验不过不会安装。
    发布与签名由 CI 完成，步骤见 README「自动更新」。
  </p>
</template>
