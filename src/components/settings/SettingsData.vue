<script setup lang="ts">
/**
 * 设置 · 数据：本地文件位置、已保存的密码。
 *
 * 路径来自 Rust 侧（各平台实际落盘位置不同，前端猜不出来），
 * 所以进入页面时现取一次；取不到就显示「不可用」而不是留空。
 */

import { computed, onMounted, ref } from "vue";
import {
  Check,
  Copy,
  Download,
  FileKey2,
  FileText,
  KeyRound,
  ScrollText,
  Trash2,
  Upload,
} from "lucide-vue-next";
import { clearAllCredentials, setAutoLogDefault, store } from "../../store";
import { sessionsPath as sessionsPathApi } from "../../api/session";
import { knownHostsPath } from "../../api/ssh";
import { sessionLogsDir } from "../../api/sessionlog";

const sessionsPath = ref("—");
const knownPath = ref("—");
const logsPath = ref("—");
const copied = ref("");
const cleared = ref(false);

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
});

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
  </div>

  <p class="note">
    <ScrollText :size="11" :stroke-width="1.6" class="note-ico" />
    开启后每次连接都会在日志目录下新建一个文件，内容是按原始字节写下的终端输出（含颜色），
    中断连接也不会覆盖上一次的文件。日志不会自动清理，长期开着记得定期清目录。
  </p>

  <div class="sec">凭据</div>
  <div class="card">
    <div class="srow">
      <span class="sico">
        <KeyRound :size="12" :stroke-width="1.5" />
      </span>
      <span class="slabel">已保存的密码</span>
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
    密码默认不落盘，每次连接时输入。勾选过「记住密码」的会话存放在系统凭据库
    （Windows 凭据管理器 / macOS 钥匙串 / Linux Secret Service），按当前登录用户加密，
    不写进应用自己的文件。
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
</template>
