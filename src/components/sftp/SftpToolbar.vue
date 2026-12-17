<script setup lang="ts">
/**
 * SFTP 面板顶部工具条：上传 / 下载 / 新建 / 重命名 / 删除 / 刷新 / 端口转发。
 * 纯展示，可用状态由父组件算好传进来。
 */

import {
  ArrowDownToLine,
  ArrowRightLeft,
  ArrowUpToLine,
  Columns2,
  FolderPlus,
  FolderUp,
  PencilLine,
  RefreshCw,
  Trash2,
} from "lucide-vue-next";

defineProps<{
  ready: boolean;
  connected: boolean;
  hasSelection: boolean;
  /** 双栏模式是否开启（左侧多一列本机目录） */
  dual?: boolean;
  /** 塞在窄列里时用：双栏按钮不显示，省出横向空间 */
  compact?: boolean;
}>();

const emit = defineEmits<{
  upload: [];
  uploadDir: [];
  download: [];
  mkdir: [];
  rename: [];
  remove: [];
  refresh: [];
  tunnel: [];
  dual: [];
}>();
</script>

<template>
  <div class="panel-toolbar">
    <span class="panel-title">SFTP</span>
    <span class="dot" :class="ready ? 'dot-online' : 'dot-offline'"></span>
    <span class="grow"></span>
    <!-- 只在面板拖宽到能放下两列时出现，窄面板点了也没意义 -->
    <button
      v-if="!compact"
      class="icon-btn dual-btn"
      :class="{ 'dual-on': dual }"
      title="本机 / 远程 双栏"
      @click="emit('dual')"
    >
      <Columns2 :size="13" :stroke-width="1.5" />
    </button>
    <button class="icon-btn" title="上传文件" :disabled="!ready" @click="emit('upload')">
      <ArrowUpToLine :size="13" :stroke-width="1.5" />
    </button>
    <button
      v-if="!compact"
      class="icon-btn"
      title="上传文件夹（含子目录）"
      :disabled="!ready"
      @click="emit('uploadDir')"
    >
      <FolderUp :size="13" :stroke-width="1.5" />
    </button>
    <button
      class="icon-btn"
      title="下载所选"
      :disabled="!ready || !hasSelection"
      @click="emit('download')"
    >
      <ArrowDownToLine :size="13" :stroke-width="1.5" />
    </button>
    <span class="tb-sep"></span>
    <button class="icon-btn" title="新建文件夹" :disabled="!ready" @click="emit('mkdir')">
      <FolderPlus :size="13" :stroke-width="1.5" />
    </button>
    <button
      class="icon-btn"
      title="重命名"
      :disabled="!ready || !hasSelection"
      @click="emit('rename')"
    >
      <PencilLine :size="13" :stroke-width="1.5" />
    </button>
    <button
      class="icon-btn"
      title="删除"
      :disabled="!ready || !hasSelection"
      @click="emit('remove')"
    >
      <Trash2 :size="13" :stroke-width="1.5" />
    </button>
    <span class="tb-sep"></span>
    <button class="icon-btn" title="刷新" :disabled="!ready" @click="emit('refresh')">
      <RefreshCw :size="13" :stroke-width="1.5" />
    </button>
    <!-- 转发只依赖 SSH 连接，SFTP 不可用时也能开；窄列里省掉，转发本来就在工具面板有一页 -->
    <button
      v-if="!compact"
      class="icon-btn"
      title="端口转发（-L / -D）"
      :disabled="!connected"
      @click="emit('tunnel')"
    >
      <ArrowRightLeft :size="13" :stroke-width="1.5" />
    </button>
  </div>
</template>

<style scoped>
/* 八个小图标排成一排时全靠辨认，加两条细分隔线分成「传输 / 文件操作 / 导航」三组 */
.tb-sep {
  flex: 0 0 auto;
  width: 1px;
  height: 12px;
  margin: 0 2px;
  background: var(--c-border-subtle);
}

/* 双栏按钮只在容器够宽时出现：容器是 SftpPane 的 .sftp */
.dual-btn {
  display: none;
}
@container (min-width: 560px) {
  .dual-btn {
    display: flex;
  }
}
.dual-on {
  color: var(--c-accent);
  background: var(--c-accent-soft);
}

/* 窄列（约 272px）里 8px 的间距太大，六个图标差一点点排不下：
   收成 4px 就不用横向滚，也不必再砍按钮 */
@container (max-width: 320px) {
  .panel-toolbar {
    gap: 4px;
  }
}
</style>
