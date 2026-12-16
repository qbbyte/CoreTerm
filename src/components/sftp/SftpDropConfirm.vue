<script setup lang="ts">
/**
 * 拖拽落点确认：目标目录在松手时定格，确认后才真正写远端。
 * 文件夹会整棵上传，这里说明清楚，避免用户以为只传了顶层。
 */

import { computed } from "vue";
import { fmtSize } from "../../store";
import type { PendingDrop } from "./useDragUpload";
import ModalDialog from "../common/ModalDialog.vue";

const props = defineProps<{
  pending: PendingDrop;
}>();

const emit = defineEmits<{
  confirm: [];
  cancel: [];
}>();

/** 找不到的路径不参与计数，也不会被上传 */
const valid = computed(() => props.pending.items.filter((i) => i.exists));
const files = computed(() => valid.value.filter((i) => !i.dir));
const dirs = computed(() => valid.value.filter((i) => i.dir));
const total = computed(() => files.value.reduce((s, i) => s + i.size, 0));
</script>

<template>
  <ModalDialog
    :open="true"
    :z-index="120"
    class="cf"
    aria-label="确认上传到远端"
    teleport
    @close="emit('cancel')"
  >
    <div class="cf-head">
      <span class="cf-title">确认上传到远端</span>
    </div>
    <div class="cf-body">
      <div class="drop-target">
        <span class="drop-target-k">目标目录</span>
        <span class="drop-target-v mono">{{ props.pending.dir || "/" }}</span>
      </div>

      <ul class="cf-list">
        <li v-for="f in props.pending.items.slice(0, 8)" :key="f.path" class="drop-item">
          <span class="ellipsis drop-nm">{{ f.name }}</span>
          <span class="drop-sz tabular">
            {{ f.dir ? "文件夹" : f.exists ? fmtSize(f.size) : "不存在" }}
          </span>
        </li>
        <li v-if="props.pending.items.length > 8" class="cf-more">
          等 {{ props.pending.items.length }} 项
        </li>
      </ul>

      <p class="cf-note drop-sum">
        {{ files.length }} 个文件<template v-if="files.length"> · {{ fmtSize(total) }}</template>
        <template v-if="dirs.length">、{{ dirs.length }} 个文件夹</template>
      </p>
      <p v-if="dirs.length" class="cf-note drop-sum">
        文件夹会连同子目录一起上传，体积按实际传输字节累计。
      </p>
      <p v-if="!valid.length" class="cf-note drop-warn">没有可上传的项。</p>
    </div>
    <div class="cf-foot">
      <button class="mini-btn" @click="emit('cancel')">取消</button>
      <button class="mini-btn primary" :disabled="!valid.length" @click="emit('confirm')">
        上传 {{ valid.length }} 项
      </button>
    </div>
  </ModalDialog>
</template>
