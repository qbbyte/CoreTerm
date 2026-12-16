<script setup lang="ts">
/**
 * 同名冲突确认：逐个文件选择覆盖、跳过或保留两者（远端自动改名）。
 * 状态直接读 `store.sftp.pendingUpload`，由 store 侧的上传探测填入。
 */

import { reactive, watch } from "vue";
import { store } from "../../store";
import type { ConflictChoice, ConflictInfo } from "../../types";
import { humanBytes } from "../../utils/bytes";
import { defaultConflictChoices, newerConflictChoices } from "../../utils/sftp";
import ModalDialog from "../common/ModalDialog.vue";

const emit = defineEmits<{
  resolve: [choices: Record<string, ConflictChoice>];
  close: [];
}>();

const choices = reactive<Record<string, ConflictChoice>>({});

watch(
  () => store.sftp.pendingUpload,
  (pending) => {
    for (const k of Object.keys(choices)) delete choices[k];
    if (pending) Object.assign(choices, defaultConflictChoices(pending.conflicts));
  },
  { immediate: true }
);

function conflicts(): ConflictInfo[] {
  return store.sftp.pendingUpload?.conflicts ?? [];
}

function setAll(choice: ConflictChoice) {
  for (const c of conflicts()) choices[c.localPath] = choice;
}

function pickNewer() {
  Object.assign(choices, newerConflictChoices(conflicts()));
}

function relation(c: ConflictInfo): string {
  if (c.localDir && c.remoteDir) {
    if (!c.nestedConflicts) return "同名目录 · 内部无同名文件";
    const more = c.nestedLimited ? "+" : "";
    const newer = c.nestedNewer ? `，${c.nestedNewer}${more} 个较新` : "";
    return `内含 ${c.nestedConflicts}${more} 个同名文件${newer}`;
  }
  if (c.localDir || c.remoteDir) return "本地与远端类型不同";
  if (!c.remoteMtime) return "远端时间未知";
  return c.localMtime > c.remoteMtime ? "本地较新" : "远端较新";
}

function metaText(c: ConflictInfo): string {
  if (c.localDir || c.remoteDir) return relation(c);
  return `${humanBytes(c.localSize)} → ${humanBytes(c.remoteSize)} · ${relation(c)}`;
}

function confirm() {
  emit("resolve", { ...choices });
}
</script>

<template>
  <ModalDialog
    :open="!!store.sftp.pendingUpload"
    :z-index="120"
    class="cf"
    aria-label="远端已存在同名条目"
    teleport
    @close="emit('close')"
  >
    <div class="cf-head">
      <span class="cf-title">远端已存在同名条目</span>
    </div>
    <div class="cf-body">
      <p class="cf-note">
        以下 {{ conflicts().length }} 个条目与远端同名，逐个选择处理方式；「保留两者」会把新文件存成
        “名称
        (1).扩展名”。同名目录可选「仅同步较新」做增量合并：远端不旧于本地的文件直接跳过，较新的才覆盖。
      </p>
      <div class="cf-bulk">
        <button class="mini-btn" @click="setAll('skip')">全部跳过</button>
        <button class="mini-btn" @click="setAll('overwrite')">全部覆盖</button>
        <button class="mini-btn" @click="setAll('keep')">全部保留两者</button>
        <button
          class="mini-btn"
          title="文件按修改时间取较新；同名目录做增量合并，远端不旧于本地的文件跳过"
          @click="pickNewer"
        >
          只传较新 / 增量合并
        </button>
      </div>
      <ul class="cf-list cf-conflicts">
        <li v-for="c in conflicts().slice(0, 12)" :key="c.localPath" class="cf-row">
          <span class="cf-name ellipsis" :title="c.localPath">{{ c.name }}</span>
          <span class="cf-meta tabular" :title="metaText(c)">{{ metaText(c) }}</span>
          <select v-model="choices[c.localPath]" class="cf-opt">
            <option value="skip">{{ c.localDir && c.remoteDir ? "跳过整个目录" : "跳过" }}</option>
            <option value="overwrite">
              {{ c.localDir && c.remoteDir ? "合并并覆盖" : "覆盖" }}
            </option>
            <option v-if="c.localDir && c.remoteDir" value="newer">仅同步较新</option>
            <option value="keep">
              {{ c.localDir && c.remoteDir ? "整目录保留两者" : "保留两者" }}
            </option>
          </select>
        </li>
        <li v-if="conflicts().length > 12" class="cf-more">
          等 {{ conflicts().length }} 个（前 12 个可单独选择）
        </li>
      </ul>
    </div>
    <div class="cf-foot">
      <button class="mini-btn" @click="emit('close')">取消</button>
      <button class="mini-btn primary" @click="confirm">开始上传</button>
    </div>
  </ModalDialog>
</template>
