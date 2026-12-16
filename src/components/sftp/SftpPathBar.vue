<script setup lang="ts">
/**
 * 路径条：上一级 + 面包屑 + 直接输入路径 + 最近访问下拉。
 *
 * 状态全在 `usePathBar` 里，这个组件只负责把事件接上去，所以父组件
 * 拿到的就是一个能独立工作的地址栏。
 */

import { CornerLeftUp, Folder, PencilLine } from "lucide-vue-next";
import { listDir, store } from "../../store";
import { isImeEnter } from "../../utils/keyboard";
import { usePathBar } from "./usePathBar";

const {
  crumbs,
  pathEdit,
  pathInput,
  pathErr,
  histOpen,
  histIdx,
  histList,
  startPathEdit,
  onPathAreaClick,
  commitPath,
  cancelPath,
  pickHistory,
  onPathEnter,
  moveHist,
  pasteIntoPath,
} = usePathBar();

/** 上一级：根目录时按钮本身是 disabled，这里再兜一次 */
async function up() {
  const p = store.sftp.remotePath;
  if (!p || p === "/") return;
  await listDir(p.slice(0, p.lastIndexOf("/")) || "/");
}

/** 组词中的回车留给输入法选词，别拿着半截路径去跳转 */
function onEnter(e: KeyboardEvent) {
  if (isImeEnter(e)) return;
  e.preventDefault();
  onPathEnter();
}
</script>

<template>
  <div class="crumbs">
    <button
      class="crumb"
      :disabled="!store.sftp.remotePath || store.sftp.remotePath === '/'"
      title="上一级"
      @click="up"
    >
      <CornerLeftUp :size="12" :stroke-width="1.5" />
    </button>
    <span class="vsep"></span>
    <input
      v-if="pathEdit !== null"
      ref="pathInput"
      v-model="pathEdit"
      class="path-input"
      spellcheck="false"
      placeholder="/var/log"
      @keydown.enter="onEnter"
      @keydown.esc.prevent="cancelPath"
      @keydown.down.prevent="moveHist(1)"
      @keydown.up.prevent="moveHist(-1)"
      @keydown.ctrl.v.prevent="pasteIntoPath"
      @keydown.meta.v.prevent="pasteIntoPath"
      @focus="histOpen = histList.length > 0"
      @blur="commitPath"
    />
    <template v-else>
      <div class="crumb-box">
        <div
          class="crumb-path"
          title="点击空白处可输入或粘贴路径，回车跳转"
          @click="onPathAreaClick"
        >
          <template v-for="(c, i) in crumbs" :key="c.path">
            <span v-if="i > 1" class="slash">/</span>
            <button class="crumb ellipsis" @click="listDir(c.path)">{{ c.label }}</button>
          </template>
        </div>
        <button class="icon-btn jump" title="输入或粘贴路径，回车跳转" @click="startPathEdit">
          <PencilLine :size="12" :stroke-width="1.5" />
        </button>
      </div>
    </template>
  </div>

  <!-- 最近跳转过的目录，点一下直达；上下键选择，回车确认 -->
  <div v-if="pathEdit !== null && histOpen && histList.length" class="path-hist">
    <button
      v-for="(h, i) in histList"
      :key="h"
      class="path-hist-i"
      :class="{ on: i === histIdx }"
      @mousedown.prevent="pickHistory(h)"
      @mouseenter="histIdx = i"
    >
      <Folder :size="11" :stroke-width="1.5" />
      <span class="ellipsis">{{ h }}</span>
    </button>
  </div>

  <div v-if="pathErr && pathEdit === null" class="path-err">{{ pathErr }}</div>
</template>
