<script setup lang="ts">
/**
 * 文件右键菜单：插入路径到终端是主入口，避免手敲长路径。
 * 坐标为视口坐标（已在父组件夹好边界），Teleport 到 body 以免被面板裁切。
 */

import {
  Copy,
  Download,
  ExternalLink,
  Eye,
  Lock,
  PencilLine,
  SquareTerminal,
  Trash2,
} from "lucide-vue-next";
import type { ContextAction, ContextMenuState } from "./useFileActions";

const props = defineProps<{
  menu: ContextMenuState;
  connected: boolean;
  ready: boolean;
}>();

const emit = defineEmits<{
  action: [action: ContextAction];
  close: [];
}>();
</script>

<template>
  <Teleport to="body">
    <div class="ctx-mask" @mousedown.self="emit('close')" @contextmenu.prevent>
      <div class="ctx" :style="{ left: props.menu.x + 'px', top: props.menu.y + 'px' }">
        <button
          class="ctx-i"
          :disabled="!props.ready || props.menu.entry.dir"
          :title="props.menu.entry.dir ? '目录不能预览内容' : '以只读方式查看文本内容'"
          @click="emit('action', 'view')"
        >
          <Eye :size="12" :stroke-width="1.5" />
          <span>查看内容</span>
        </button>
        <button
          class="ctx-i"
          :disabled="!props.ready || props.menu.entry.dir"
          :title="
            props.menu.entry.dir ? '目录不能编辑' : '下载到临时目录用本机编辑器打开，保存后自动回传'
          "
          @click="emit('action', 'edit')"
        >
          <ExternalLink :size="12" :stroke-width="1.5" />
          <span>用本机编辑器打开</span>
        </button>
        <button
          class="ctx-i"
          :disabled="!props.connected"
          :title="props.connected ? '粘贴到当前命令后面，不自动回车' : '终端尚未连接'"
          @click="emit('action', 'insert')"
        >
          <SquareTerminal :size="12" :stroke-width="1.5" />
          <span>插入路径到终端</span>
        </button>
        <button class="ctx-i" @click="emit('action', 'copy')">
          <Copy :size="12" :stroke-width="1.5" />
          <span>复制路径</span>
        </button>
        <button
          class="ctx-i"
          :disabled="!props.ready"
          :title="props.menu.entry.dir ? '连同子目录一起下载' : '下载到本地目录'"
          @click="emit('action', 'download')"
        >
          <Download :size="12" :stroke-width="1.5" />
          <span>下载</span>
        </button>
        <button class="ctx-i" :disabled="!props.ready" @click="emit('action', 'rename')">
          <PencilLine :size="12" :stroke-width="1.5" />
          <span>重命名</span>
        </button>
        <button
          class="ctx-i"
          :disabled="!props.ready"
          title="改权限位与属主（改属主需要 root / sudo）"
          @click="emit('action', 'perm')"
        >
          <Lock :size="12" :stroke-width="1.5" />
          <span>权限与属主</span>
        </button>
        <button class="ctx-i danger" :disabled="!props.ready" @click="emit('action', 'delete')">
          <Trash2 :size="12" :stroke-width="1.5" />
          <span>删除</span>
        </button>
      </div>
    </div>
  </Teleport>
</template>
