<script setup lang="ts">
/**
 * 网络页（工具面板的「网络」标签）：端口占用 + 防火墙规则两个子视图。
 *
 * 合在一页是因为它们本来就是同一个问题：端口在监听 ≠ 防火墙放行。所以端口
 * 每一行末尾带一个状态点（放行 / 仅特定来源 / 未放行 / 不知道），切到防火墙
 * 子视图能看到具体是哪条规则给的结论。
 *
 * 防火墙只读：改规则要 reload，`ufw enable` 时没放行 22 会把自己的连接一起
 * 掐掉，这种操作留给面板和命令行，这里只负责看清楚。
 */

import { computed, onMounted, onUnmounted, ref, watch } from "vue";
import { RefreshCw, ShieldAlert, ShieldCheck } from "lucide-vue-next";

import {
  portPolicy,
  refreshFirewall,
  refreshPorts,
  startFirewallPolling,
  startPortPolling,
  stopFirewallPolling,
  stopPortPolling,
  store,
} from "../../store";
import type { PortEntry } from "../../types";
import { summarizeExposure } from "../../utils/exposure";
import SudoPrompt from "./SudoPrompt.vue";

const view = ref<"ports" | "fw">("ports");
const filter = ref<"all" | "tcp" | "udp" | "risky">("all");

const all = computed(() => store.ports.entries);
const tcpCount = computed(() => all.value.filter((p) => p.proto.startsWith("tcp")).length);
const udpCount = computed(() => all.value.filter((p) => p.proto.startsWith("udp")).length);

const fw = computed(() => store.fw);

/** 摘要：按放行处境分桶，外加「通配 + 放行 + 敏感端口」的高危清单 */
const exposure = computed(() =>
  summarizeExposure(all.value, (p) => portPolicy(p.port, p.proto, fw.value))
);

const rows = computed(() => {
  if (filter.value === "risky") return exposure.value.risky;
  if (filter.value === "tcp") return all.value.filter((p) => p.proto.startsWith("tcp"));
  if (filter.value === "udp") return all.value.filter((p) => p.proto.startsWith("udp"));
  return all.value;
});

const connected = computed(() => Boolean(store.conn.sessionId));
/** 只在真有数据时提示权限，空列表提示这个会误导 */
const showLimited = computed(() => store.ports.limited && all.value.length > 0);

/** 防火墙数据可用时才标状态点，否则留空，不给人"都放行"的错觉 */
const fwUsable = computed(() => fw.value.active && !fw.value.needRoot);

/** 读不到防火墙时的一句话原因：摘要行只给它留一小截，细说放 title */
const fwReason = computed(() => {
  if (fw.value.needRoot) return "需要 root";
  if (!fw.value.installed.length) return "未装防火墙";
  return fw.value.active ? "认不出规则" : "未启用";
});
const fwReasonTitle = computed(() => {
  if (fw.value.needRoot)
    return "读 ufw 状态需要 root：切到防火墙子视图填一次 sudo 口令，或换 root 账号连接";
  if (!fw.value.installed.length)
    return "远端没装 ufw / firewalld / nftables / iptables，端口放行情况无从判断";
  return fw.value.active
    ? "防火墙在跑，但规则是表达式（nftables / iptables），认不出具体端口就不下「放行」的结论"
    : "装了防火墙但没启用：此时能不能连取决于别的设备，端口页不做推断";
});

const loading = computed(() => (view.value === "ports" ? store.ports.loading : store.fwLoading));
function refresh() {
  void refreshPorts();
  void refreshFirewall();
}

function rowKey(p: { proto: string; port: number; pid: number; addr: string }) {
  return `${p.proto}-${p.port}-${p.pid}-${p.addr}`;
}

/** 端口的防火墙处境 → 点的颜色与说明 */
function policyOf(p: PortEntry) {
  const policy = portPolicy(p.port, p.proto, fw.value);
  const map = {
    open: { cls: "ok", label: "已放行" },
    limited: { cls: "part", label: "仅特定来源放行" },
    blocked: { cls: "no", label: "防火墙未放行" },
  } as const;
  return policy ? map[policy] : { cls: "", label: "" };
}

const actionCls = (action: string) => {
  const a = action.toLowerCase();
  if (a === "allow" || a === "accept") return "ok";
  if (a === "deny" || a === "drop" || a === "reject") return "no";
  if (a === "limit") return "part";
  return "";
};

const backendLabel = computed(() => {
  const b = fw.value.backend;
  if (b === "none") return "未检测到";
  return b;
});

const stateLabel = computed(() => {
  if (fw.value.needRoot) return "需 root";
  if (fw.value.active) return "已启用";
  if (fw.value.backend === "firewalld") return "未运行";
  return "未启用";
});

onMounted(() => {
  startPortPolling();
  startFirewallPolling();
});
onUnmounted(() => {
  stopPortPolling();
  stopFirewallPolling();
});

// 切标签等于换了台机器，马上重扫，不等下一轮
watch(
  () => store.conn.sessionId,
  () => {
    void refreshPorts();
    void refreshFirewall();
  }
);
</script>

<template>
  <div class="ports">
    <div class="bar">
      <div class="segs views">
        <button class="seg" :class="{ on: view === 'ports' }" @click="view = 'ports'">
          端口 <span class="tabular">{{ all.length }}</span>
        </button>
        <button class="seg" :class="{ on: view === 'fw' }" @click="view = 'fw'">
          <ShieldCheck :size="11" :stroke-width="1.5" class="seg-ico" />
          防火墙 <span class="tabular">{{ fw.rules.length }}</span>
        </button>
      </div>

      <template v-if="view === 'ports'">
        <div class="segs">
          <button class="seg" :class="{ on: filter === 'all' }" @click="filter = 'all'">
            全部
          </button>
          <button class="seg" :class="{ on: filter === 'tcp' }" @click="filter = 'tcp'">
            TCP <span class="tabular">{{ tcpCount }}</span>
          </button>
          <button class="seg" :class="{ on: filter === 'udp' }" @click="filter = 'udp'">
            UDP <span class="tabular">{{ udpCount }}</span>
          </button>
        </div>
        <span v-if="store.ports.source" class="src">来源 {{ store.ports.source }}</span>
      </template>

      <span class="grow"></span>

      <span
        v-if="view === 'ports' && showLimited"
        class="warn-txt"
        title="普通用户只能看到自己名下进程，填 sudo 口令可看全"
      >
        进程名需 root
      </span>

      <button class="refresh" :class="{ busy: loading }" title="立即刷新" @click="refresh()">
        <RefreshCw :size="12" :stroke-width="1.5" />
      </button>
    </div>

    <!-- 进程名不全时给一条提权入口：只读采集，口令只留在内存 -->
    <SudoPrompt v-if="view === 'ports' && showLimited" />

    <!-- 暴露面摘要：把「放行了几个洞」直接数出来，省得一行行数状态点 -->
    <div v-if="view === 'ports' && connected && all.length" class="expo">
      <template v-if="fwUsable">
        <span class="expo-item">
          <span class="dot ok"></span>放行 <b class="tabular">{{ exposure.open }}</b>
        </span>
        <span class="expo-item">
          <span class="dot part"></span>仅特定来源 <b class="tabular">{{ exposure.limited }}</b>
        </span>
        <span class="expo-item">
          <span class="dot no"></span>未放行 <b class="tabular">{{ exposure.blocked }}</b>
        </span>
        <span v-if="exposure.unknown" class="expo-item">
          <span class="dot"></span>未知 <b class="tabular">{{ exposure.unknown }}</b>
        </span>
      </template>
      <span v-else class="expo-item">
        <span class="dot"></span>未知 <b class="tabular">{{ exposure.total }}</b>
      </span>
      <span v-if="!fwUsable" class="expo-note" :title="fwReasonTitle">{{ fwReason }}</span>
      <!-- 高危放摘要行里，别塞进上面那排胶囊：窄面板里它会被横向滚出可视区 -->
      <button
        v-if="exposure.risky.length"
        class="expo-btn"
        :class="{ on: filter === 'risky' }"
        :title="`对外监听且被放行的敏感端口：${exposure.risky.map((p) => p.port).join(', ')}（点一下只看它们）`"
        @click="filter = filter === 'risky' ? 'all' : 'risky'"
      >
        <ShieldAlert :size="11" :stroke-width="1.6" />
        高危 <b class="tabular">{{ exposure.risky.length }}</b>
      </button>
    </div>

    <!-- 端口 -->
    <template v-if="view === 'ports'">
      <div v-if="!connected" class="hint">连接一台主机后即可查看端口占用</div>
      <div v-else-if="store.ports.error && !rows.length" class="hint">
        {{ store.ports.error }}
      </div>
      <div v-else-if="!rows.length" class="hint">
        {{ store.ports.loading ? "正在扫描…" : "没有监听中的端口" }}
      </div>

      <div v-else class="scroll-y list">
        <div v-for="p in rows" :key="rowKey(p)" class="row">
          <span class="port tabular">{{ p.port }}</span>
          <span class="proto" :class="p.proto.startsWith('udp') ? 'is-udp' : 'is-tcp'">
            {{ p.proto }}
          </span>
          <span class="addr mono ellipsis" :title="p.addr">{{ p.addr }}</span>
          <span
            class="proc ellipsis"
            :title="p.process ? `${p.process}（pid ${p.pid}）` : '未知：可能需要 root 权限'"
          >
            {{ p.process || "—" }}
            <span v-if="p.pid" class="pid tabular">{{ p.pid }}</span>
          </span>
          <span
            class="dot"
            :class="fwUsable ? policyOf(p).cls : ''"
            :title="fwUsable ? policyOf(p).label || '防火墙状态未知' : '没有可用的防火墙信息'"
          ></span>
        </div>
      </div>
    </template>

    <!-- 防火墙 -->
    <template v-else>
      <div v-if="!connected" class="hint">
        <div>连接一台主机后即可查看防火墙</div>
      </div>

      <template v-else>
        <div class="fw-head">
          <div class="fw-line">
            <span class="fw-name">{{ backendLabel }}</span>
            <span class="fw-state" :class="fw.active ? 'ok' : ''">{{ stateLabel }}</span>
            <span v-if="fw.defaultZone" class="fw-zone">{{ fw.defaultZone }}</span>
            <span class="grow"></span>
            <span v-if="fw.truncated" class="warn-txt" title="规则太多，只显示了前面一部分">
              已截断
            </span>
          </div>
          <div v-if="fw.active && !fw.needRoot" class="fw-policy">
            默认策略
            <span class="mono">{{ fw.defaultIncoming || "—" }}</span> 入 /
            <span class="mono">{{ fw.defaultOutgoing || "—" }}</span> 出
          </div>
          <div v-if="fw.note" class="fw-note">{{ fw.note }}</div>
        </div>

        <div v-if="fw.needRoot" class="hint">
          <div>
            {{ fw.error || "读取防火墙需要 root 权限" }}
            <div class="sub">
              填当前账号的 sudo 口令即可只读地读一次；口令只留在这次运行的内存里，不写盘、不进凭据库
            </div>
          </div>
          <SudoPrompt />
        </div>
        <div v-else-if="fw.error && !fw.rules.length" class="hint">{{ fw.error }}</div>
        <div v-else-if="!fw.active" class="hint">
          <div>
            {{
              fw.backend === "none"
                ? "远端没有 ufw / firewalld / nftables / iptables"
                : "防火墙当前未启用，入方向流量不受它限制"
            }}
            <div class="sub">云服务器的安全组在云控制台，不在服务器内部</div>
          </div>
        </div>
        <div v-else-if="!fw.rules.length" class="hint">
          <div>没有额外规则，一切按默认策略走</div>
        </div>

        <div v-else class="scroll-y list fw-list">
          <div v-for="(r, i) in fw.rules" :key="`${i}-${r.target}-${r.action}`" class="rule">
            <span class="act" :class="actionCls(r.action)">{{ r.action }}</span>
            <span class="tgt mono ellipsis" :title="r.comment || r.target">{{ r.target }}</span>
            <span class="rproto">{{ r.proto }}</span>
            <span class="from ellipsis" :title="r.from">{{ r.from || "—" }}</span>
          </div>
        </div>

        <div class="foot">只读 · 改规则请用面板或命令行</div>
      </template>
    </template>
  </div>
</template>

<style scoped>
.ports {
  display: flex;
  flex-direction: column;
  min-height: 0;
  background: var(--c-bg-subtle);
}

.bar {
  display: flex;
  align-items: center;
  gap: var(--s-2);
  flex: 0 0 auto;
  height: 30px;
  padding: 0 var(--pad-panel-x);
  /* 面板窄到 268px 时放不下四组胶囊：横向滚，别把中文折成一列 */
  overflow-x: auto;
  overflow-y: hidden;
  scrollbar-width: none;
}
.bar::-webkit-scrollbar {
  display: none;
}
.bar > :not(.grow) {
  flex: 0 0 auto;
  white-space: nowrap;
}

/* 窄面板里「来源 ss -tulnp」这种长串最占地方且不是每次都要看，先让它退场 */
@container toolpanel (max-width: 430px) {
  .src {
    display: none;
  }
}

.segs {
  display: flex;
  gap: 2px;
}

/* 视图切换比协议过滤高一级：留一道分隔线，避免两组胶囊混在一起 */
.views {
  padding-right: var(--s-2);
  border-right: 1px solid var(--c-border-subtle);
}

.seg {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  height: 22px;
  padding: 0 var(--s-2);
  border-radius: var(--r-xs);
  font-size: var(--fs-11);
  color: var(--c-text-secondary);
}
.seg:hover {
  background: var(--c-bg-hover);
}
.on {
  background: var(--c-accent-soft);
  color: var(--c-accent);
  font-weight: 600;
}

/* 高危胶囊：平时只有一只，用危险色把它从摘要里挑出来；选中后整行只留它 */
.seg-warn {
  color: var(--c-danger);
}
.seg-warn.on {
  background: var(--c-bg-active);
  color: var(--c-danger);
}

/* 暴露面摘要：一行小字，四个分桶；放不下就折行，不横向滚 */
.expo {
  display: flex;
  align-items: center;
  flex: 0 0 auto;
  flex-wrap: wrap;
  gap: var(--s-3);
  padding: 1px var(--pad-panel-x) 3px;
  font-size: var(--fs-11);
  color: var(--c-text-secondary);
}
.expo-item {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  white-space: nowrap;
}
.expo-item b {
  font-weight: 600;
  color: var(--c-text-primary);
}
/* 读不到防火墙时的原因：一行小字接在「未知 N」后面，不抢镜 */
.expo-note {
  font-size: var(--fs-11);
  color: var(--c-text-tertiary);
  cursor: help;
}
.expo-btn {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  height: 18px;
  padding: 0 6px;
  border-radius: var(--r-xs);
  font-size: var(--fs-11);
  color: var(--c-danger);
  background: var(--c-danger-soft);
}
.expo-btn b {
  font-weight: 600;
}
.expo-btn.on {
  box-shadow: inset 0 0 0 1px var(--c-danger);
}

.seg-ico {
  flex: 0 0 auto;
}

.src {
  font-size: var(--fs-11);
  color: var(--c-text-tertiary);
}

.warn-txt {
  font-size: var(--fs-11);
  color: var(--c-warning);
}

.refresh {
  display: flex;
  align-items: center;
  justify-content: center;
  width: 22px;
  height: 22px;
  border-radius: var(--r-xs);
  color: var(--c-text-tertiary);
}
.refresh:hover {
  background: var(--c-bg-hover);
  color: var(--c-text-primary);
}
.refresh.busy {
  opacity: 0.5;
}

.list {
  flex: 1 1 auto;
  background: var(--c-bg-surface);
}

.row {
  display: grid;
  /* 端口和协议按内容给宽，地址定宽（超长省略），进程吃掉剩余空间，末尾一颗状态点 */
  grid-template-columns: 52px 46px 150px minmax(120px, 1fr) 12px;
  align-items: center;
  gap: var(--s-2);
  height: 26px;
  padding: 0 var(--pad-panel-x);
  border-bottom: 1px solid var(--c-border-subtle);
  font-size: var(--fs-12);
}
.row:hover {
  background: var(--c-bg-hover);
}

.port {
  text-align: right;
  font-weight: 600;
  color: var(--c-text-primary);
}

.proto {
  justify-self: start;
  font-size: 10px;
  padding: 1px 6px;
  border-radius: var(--r-xs);
  text-align: center;
}
.is-tcp {
  color: var(--c-accent);
  background: var(--c-accent-soft);
}
.is-udp {
  color: var(--c-success);
  background: var(--c-success-soft);
}

.addr {
  font-size: var(--fs-11);
  color: var(--c-text-secondary);
}

.proc {
  display: flex;
  align-items: baseline;
  gap: 5px;
  min-width: 0;
  color: var(--c-text-primary);
}

.pid {
  font-size: 10px;
  color: var(--c-text-tertiary);
}

/* 防火墙状态点：绿=放行，黄=仅特定来源，红=未放行，灰=不知道 */
.dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: var(--c-border-strong);
  justify-self: center;
}
.dot.ok {
  background: var(--c-success);
}
.dot.part {
  background: var(--c-warning);
}
.dot.no {
  background: var(--c-danger);
}
.fw-head {
  flex: 0 0 auto;
  display: flex;
  flex-direction: column;
  gap: 3px;
  padding: var(--s-2) var(--pad-panel-x);
  background: var(--c-bg-surface);
  border-bottom: 1px solid var(--c-border-subtle);
}

.fw-line {
  display: flex;
  align-items: center;
  gap: var(--s-2);
  min-width: 0;
}

.fw-name {
  font-size: var(--fs-12);
  font-weight: 600;
  color: var(--c-text-primary);
}

.fw-state {
  font-size: 10px;
  padding: 1px 6px;
  border-radius: var(--r-xs);
  color: var(--c-text-tertiary);
  background: var(--c-bg-subtle);
}
.fw-state.ok {
  color: var(--c-success);
  background: var(--c-success-soft);
}

.fw-zone {
  font-size: 10px;
  color: var(--c-text-tertiary);
}

.fw-policy,
.fw-note {
  font-size: var(--fs-11);
  color: var(--c-text-tertiary);
}

.fw-list {
  min-height: 0;
}

.rule {
  display: grid;
  grid-template-columns: 46px minmax(70px, 1fr) 34px minmax(60px, 80px);
  align-items: center;
  gap: var(--s-2);
  height: 26px;
  padding: 0 var(--pad-panel-x);
  border-bottom: 1px solid var(--c-border-subtle);
  font-size: var(--fs-11);
}
.rule:hover {
  background: var(--c-bg-hover);
}

.act {
  font-size: 10px;
  text-align: center;
  padding: 1px 0;
  border-radius: var(--r-xs);
  color: var(--c-text-secondary);
  background: var(--c-bg-subtle);
}
.act.ok {
  color: var(--c-success);
  background: var(--c-success-soft);
}
.act.no {
  color: var(--c-danger);
  background: var(--c-danger-soft);
}
.act.part {
  color: var(--c-warning);
  background: var(--c-warning-soft);
}

.tgt {
  color: var(--c-text-primary);
}

.rproto {
  font-size: 10px;
  color: var(--c-text-tertiary);
  text-align: center;
}

.from {
  font-size: 10px;
  color: var(--c-text-secondary);
}

.foot {
  flex: 0 0 auto;
  padding: 3px var(--pad-panel-x);
  font-size: 10px;
  color: var(--c-text-tertiary);
  background: var(--c-bg-surface);
  border-top: 1px solid var(--c-border-subtle);
}

.hint {
  display: flex;
  align-items: center;
  justify-content: center;
  flex: 1 1 auto;
  padding: var(--s-3) var(--pad-panel-x);
  font-size: var(--fs-12);
  color: var(--c-text-tertiary);
  text-align: center;
  background: var(--c-bg-surface);
}

.sub {
  margin-top: 4px;
  font-size: 10px;
  color: var(--c-text-tertiary);
  opacity: 0.8;
}
</style>
