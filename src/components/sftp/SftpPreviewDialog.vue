<script setup lang="ts">
/**
 * 远端文本文件预览：只读，不提供编辑与保存。
 *
 * 内容按 256 KB 一块增量加载，滚动到底部自动取下一块，直到 `eof`，
 * 因此没有「只能看前 512 KB」的限制。自动加载在 2 MB 后停手，改为手动点
 * 「继续加载」：单个 `<pre>` 塞太多文本会让渲染明显变卡，不如让用户自己决定。
 */
import { computed, onBeforeUnmount, ref } from "vue";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { ArrowDownToLine, Copy, FileText, FileWarning, LoaderCircle, X } from "lucide-vue-next";
import { closePreview, fmtSize, loadMorePreview, pickAndDownloadPaths, store } from "../../store";
import ModalDialog from "../common/ModalDialog.vue";

/** 自动继续加载的软上限，超过后交给用户手动触发 */
const AUTO_LOAD_BYTES = 2 * 1024 * 1024;

const pv = computed(() => store.sftp.preview);
const autoLoading = computed(
  () => !!pv.value && !pv.value.eof && pv.value.loaded < AUTO_LOAD_BYTES
);

const textRef = ref<HTMLElement>();

/** 滚到底部附近就取下一块；已经超过软上限时不再自动取 */
function onScroll() {
  const cur = pv.value;
  const el = textRef.value;
  if (!cur || !el || cur.eof || cur.binary || cur.loadingMore) return;
  if (cur.loaded >= AUTO_LOAD_BYTES) return;
  if (el.scrollTop + el.clientHeight >= el.scrollHeight - 240) void loadMorePreview();
}

const copied = ref(false);
let copyTimer: number | null = null;

async function copyAll() {
  const cur = pv.value;
  if (!cur || cur.binary) return;
  try {
    await writeText(cur.text);
    copied.value = true;
    if (copyTimer !== null) window.clearTimeout(copyTimer);
    copyTimer = window.setTimeout(() => {
      copied.value = false;
    }, 1600);
  } catch {
    store.sftp.error = "写入剪贴板失败";
  }
}

function download() {
  const cur = pv.value;
  if (cur) void pickAndDownloadPaths([cur.path]);
}

onBeforeUnmount(() => {
  if (copyTimer !== null) window.clearTimeout(copyTimer);
});
</script>

<template>
  <ModalDialog
    :open="true"
    variant="solid"
    :aria-label="`预览 ${pv?.name ?? ''}`"
    width="min(920px, 100%)"
    height="min(680px, 100%)"
    :z-index="70"
    mask-padding="32px"
    teleport
    no-context-menu
    @close="closePreview"
  >
    <header class="pv-head">
      <FileText :size="14" :stroke-width="1.5" />
      <span class="pv-name">{{ pv?.name ?? "读取中…" }}</span>
      <span v-if="pv" class="pv-size tabular">{{ fmtSize(pv.size) }}</span>
      <span class="grow"></span>
      <button class="pv-x" title="关闭（Esc）" @click="closePreview">
        <X :size="14" :stroke-width="1.5" />
      </button>
    </header>

    <div v-if="store.sftp.previewLoading" class="pv-loading">
      <LoaderCircle :size="16" :stroke-width="1.5" class="pv-spin" />
      <span>读取中…</span>
    </div>

    <template v-else-if="pv">
      <div class="pv-meta">
        <span class="pv-path mono ellipsis">{{ pv.path }}</span>
        <span class="pv-tag">
          已加载 {{ fmtSize(pv.loaded)
          }}<template v-if="pv.size"> / {{ fmtSize(pv.size) }}</template>
        </span>
        <span v-if="!pv.binary" class="pv-tag" title="后端探测的编码，整份文件统一按它解码">
          {{ pv.encoding }}
        </span>
        <span v-if="pv.binary" class="pv-tag">二进制</span>
        <span v-else-if="pv.eof" class="pv-tag">已到末尾</span>
        <span v-else-if="!autoLoading" class="pv-tag warn">较大：需手动继续</span>
      </div>

      <pre v-if="!pv.binary" ref="textRef" class="pv-text" @scroll="onScroll">{{ pv.text }}</pre>
      <div v-else class="pv-empty">
        <FileWarning :size="22" :stroke-width="1.5" />
        <p>这个文件不是纯文本，预览已跳过。</p>
        <p class="pv-note">可以先下载到本地，再用合适的工具打开。</p>
      </div>
    </template>

    <footer class="pv-foot">
      <button class="pv-btn" :disabled="!pv || pv.binary" @click="copyAll">
        <Copy :size="12" :stroke-width="1.5" />
        <span>{{ copied ? "已复制" : pv?.eof ? "复制全文" : "复制已加载" }}</span>
      </button>
      <button class="pv-btn" :disabled="!pv" @click="download">
        <ArrowDownToLine :size="12" :stroke-width="1.5" />
        <span>下载</span>
      </button>
      <button
        v-if="pv && !pv.binary && !pv.eof"
        class="pv-btn"
        :disabled="pv.loadingMore"
        @click="loadMorePreview"
      >
        <LoaderCircle v-if="pv.loadingMore" :size="12" :stroke-width="1.5" class="pv-spin" />
        <ArrowDownToLine v-else :size="12" :stroke-width="1.5" />
        <span>{{ pv.loadingMore ? "加载中…" : "继续加载" }}</span>
      </button>
      <span class="grow"></span>
      <button class="pv-btn primary" @click="closePreview">关闭</button>
    </footer>
  </ModalDialog>
</template>
