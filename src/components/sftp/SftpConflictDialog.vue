<script setup lang="ts">
/**
 * 同名覆盖确认：覆盖会丢原文件，必须显式点头。
 * 状态直接读 `store.sftp.pendingUpload`，由 store 侧的上传探测填入。
 */

import { store } from "../../store";
import ModalDialog from "../common/ModalDialog.vue";

const emit = defineEmits<{
  skip: [];
  overwrite: [];
  close: [];
}>();

const conflicts = () => store.sftp.pendingUpload?.conflicts ?? [];
</script>

<template>
  <ModalDialog
    :open="!!store.sftp.pendingUpload"
    :z-index="120"
    class="cf"
    aria-label="远端已存在同名文件"
    teleport
    @close="emit('close')"
  >
    <div class="cf-head">
      <span class="cf-title">远端已存在同名文件</span>
    </div>
    <div class="cf-body">
      <p class="cf-note">以下 {{ conflicts().length }} 个文件会被覆盖，原内容不可恢复。</p>
      <ul class="cf-list">
        <li v-for="n in conflicts().slice(0, 6)" :key="n" class="ellipsis">{{ n }}</li>
        <li v-if="conflicts().length > 6" class="cf-more">等 {{ conflicts().length }} 个</li>
      </ul>
    </div>
    <div class="cf-foot">
      <button class="mini-btn" @click="emit('close')">取消</button>
      <button class="mini-btn" @click="emit('skip')">跳过同名</button>
      <button class="mini-btn danger" @click="emit('overwrite')">全部覆盖</button>
    </div>
  </ModalDialog>
</template>
