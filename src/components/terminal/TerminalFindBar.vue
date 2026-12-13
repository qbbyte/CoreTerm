<script setup lang="ts">
/**
 * 终端内查找条。挂载即抢焦点并全选，父组件不用再 nextTick 去摸 DOM。
 */
import { onMounted, ref } from "vue";
import { ChevronDown, ChevronUp, Search } from "lucide-vue-next";
import { isImeEnter } from "../../utils/keyboard";

const text = defineModel<string>({ required: true });

const emit = defineEmits<{ next: []; prev: []; close: [] }>();

const input = ref<HTMLInputElement>();

onMounted(() => {
  input.value?.focus();
  input.value?.select();
});

// 组词时的回车交给输入法选词，不要跳下一个结果
function onEnter(e: KeyboardEvent) {
  if (isImeEnter(e)) return;
  e.preventDefault();
  if (e.shiftKey) emit("prev");
  else emit("next");
}
</script>

<template>
  <div class="find-bar">
    <Search :size="12" :stroke-width="1.5" class="find-ico" />
    <input
      ref="input"
      v-model="text"
      class="find-input"
      placeholder="在终端中查找"
      spellcheck="false"
      @keydown.enter="onEnter"
      @keydown.esc.prevent="emit('close')"
    />
    <button class="find-btn" title="上一个（Shift+Enter）" @click="emit('prev')">
      <ChevronUp :size="12" :stroke-width="1.5" />
    </button>
    <button class="find-btn" title="下一个（Enter）" @click="emit('next')">
      <ChevronDown :size="12" :stroke-width="1.5" />
    </button>
    <button class="find-btn" title="关闭（Esc）" @click="emit('close')">
      <span class="find-x">×</span>
    </button>
  </div>
</template>
