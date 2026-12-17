<script setup lang="ts">
/**
 * 左列：上半区会话树、下半区文件（SFTP），中间一条可拖的横缝。
 *
 * 这个骨架借鉴的是 MobaXterm 那种「左边一列管所有会变的列表」：切机器和传文件
 * 是同一件事的两半，放一列里视线不用横跨整个窗口。没照抄的地方是它的双栏 SFTP ——
 * 240px 里再切两半，两边都只剩文件名，所以窄列只放远端一栏（见 SftpPane 的 compact）。
 */

import { computed, ref } from "vue";
import { CloudUpload } from "lucide-vue-next";

import HostTree from "./HostTree.vue";
import SftpPane from "./SftpPane.vue";
import { store } from "../store";
import { useResizer } from "../composables/useResizer";

const emit = defineEmits<{ connect: [id: string] }>();

const fileHandle = ref<HTMLElement | null>(null);

/**
 * SFTP 没跑起来时（还没连主机、或当前标签是本地终端）整块收成一行提示。
 * 之前这里固定占 180–340px 来显示一句「通道尚未接入」，白白切掉会话树能用的高度。
 * 只有 idle 才收：loading / ready / error 都要展开，尤其 error 得让人看见原因。
 */
const idle = computed(() => store.sftp.status === "idle");

/**
 * 上限按窗口高度算：矮窗里把文件区拖到 400 高，会话树就只剩标题栏那一行了。
 * 62% 这条线保证树至少还有 38%（1000px 高的窗口里约 380px，够放十几台机器）。
 */
const { dragging } = useResizer(fileHandle, {
  axis: "y",
  cssVar: "--h-files",
  min: 140,
  max: () => Math.max(200, Math.round(window.innerHeight * 0.62)),
  invert: true,
  key: "files",
});
</script>

<template>
  <div class="side">
    <HostTree class="tree-part" @connect="emit('connect', $event)" />
    <div
      ref="fileHandle"
      class="side-split"
      :class="{ 'is-dragging': dragging, 'is-idle': idle }"
      title="拖动调整文件区高度，双击恢复默认"
    ></div>
    <SftpPane v-if="!idle" compact class="file-part" />
    <!-- 没有可用通道时不摆一整个空面板：一行说清楚，高度还给上面的会话树 -->
    <div v-else class="file-idle" title="连上主机后这里显示远端文件（SFTP）">
      <CloudUpload :size="12" :stroke-width="1.5" />
      <span>SFTP 文件</span>
      <span class="idle-hint">连上主机后显示</span>
    </div>
  </div>
</template>

<style scoped>
.side {
  display: flex;
  flex-direction: column;
  min-width: 0;
  min-height: 0;
  height: 100%;
}

.tree-part {
  flex: 1 1 auto;
  min-height: 96px;
}

/* 横缝：平时是一根 1px 的边，hover / 拖动时透出强调色，和网格上的竖缝同一套语言 */
.side-split {
  position: relative;
  flex: 0 0 auto;
  height: 5px;
  margin: -2px 0;
  cursor: row-resize;
  touch-action: none;
  z-index: 2;
}
.side-split::after {
  content: "";
  position: absolute;
  inset: 0;
  margin: auto;
  width: 100%;
  height: 1px;
  border-radius: 2px;
  background: var(--c-border-subtle);
  transition:
    opacity var(--dur-fast) var(--ease),
    height var(--dur-fast) var(--ease),
    background var(--dur-fast) var(--ease);
}
.side-split:hover::after,
.side-split.is-dragging::after {
  height: 2px;
  background: var(--c-accent);
  opacity: 0.55;
}
/* 文件区收起时没有缝可拖：display:none 不影响 useResizer 已绑好的监听，
   展开后缝一出现仍然能拖 */
.side-split.is-idle {
  display: none;
}

/* 未连接的一行提示：高度固定 32，和面板工具栏同高，视觉上仍是「卡片的下半截」 */
.file-idle {
  display: flex;
  flex: 0 0 auto;
  align-items: center;
  gap: 6px;
  height: 32px;
  padding: 0 10px;
  border-top: 1px solid var(--c-border-subtle);
  font-size: var(--fs-12);
  color: var(--c-text-secondary);
  user-select: none;
}
.file-idle .idle-hint {
  margin-left: auto;
  font-size: var(--fs-11);
  color: var(--c-text-tertiary);
}

.file-part {
  flex: 0 0 auto;
  height: var(--h-files);
  min-height: 0;
  border-top: 1px solid var(--c-border-subtle);
}
</style>
