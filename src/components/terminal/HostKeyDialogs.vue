<script setup lang="ts">
/**
 * 主机密钥的两层阻断界面：
 * - 首次连接（TOFU）：让用户核对指纹后写入 known_hosts
 * - 指纹变化：直接阻断，必须手动移除旧记录才能重连
 *
 * 两者互斥，指纹变化的优先级更高（后端只会返回其中一种）。
 *
 * 遮罩只盖住终端面板（`scope="pane"`），不是整窗模态 —— 旁边的主机库和设置
 * 仍该看得见。指纹变化那层是强制阻断：点遮罩、按 Esc 都不关，只能二选一。
 */
import ModalDialog from "../common/ModalDialog.vue";
import type { MismatchInfo, PendingKey } from "./useConnection";

defineProps<{
  pendingKey: PendingKey | null;
  mismatch: MismatchInfo | null;
}>();

const emit = defineEmits<{
  dismissKey: [];
  trust: [];
  dismissMismatch: [];
  forget: [];
}>();
</script>

<template>
  <!-- 首次连接：TOFU 确认 -->
  <ModalDialog
    v-if="pendingKey"
    :open="true"
    width="420px"
    :z-index="5"
    scope="pane"
    aria-label="首次连接该主机"
    @close="emit('dismissKey')"
  >
    <div class="hk-head">
      <span class="hk-dot warn"></span>
      <span class="hk-title">首次连接该主机</span>
    </div>
    <div class="hk-body">
      <div class="hk-row">
        <span class="hk-k">主机</span>
        <span class="hk-v mono">{{ pendingKey.host }}:{{ pendingKey.port }}</span>
      </div>
      <div class="hk-row">
        <span class="hk-k">密钥类型</span>
        <span class="hk-v mono">{{ pendingKey.keyType }}</span>
      </div>
      <div class="hk-row">
        <span class="hk-k">指纹</span>
        <span class="hk-v mono fp">{{ pendingKey.fingerprint }}</span>
      </div>
      <p class="hk-note">
        请与服务器管理员核对指纹。信任后写入 known_hosts，后续指纹变化将被直接阻断。
      </p>
    </div>
    <div class="hk-foot">
      <button class="btn-ghost btn-tiny" @click="emit('dismissKey')">取消</button>
      <button class="btn-primary btn-tiny" @click="emit('trust')">信任并连接</button>
    </div>
  </ModalDialog>

  <!-- 指纹变化：强制阻断 -->
  <ModalDialog
    v-else-if="mismatch"
    :open="true"
    width="420px"
    :z-index="5"
    scope="pane"
    aria-label="主机密钥已变化"
    :close-on-mask="false"
    :close-on-esc="false"
  >
    <div class="hk-head">
      <span class="hk-dot danger"></span>
      <span class="hk-title danger-text">主机密钥已变化，连接已阻断</span>
    </div>
    <div class="hk-body">
      <div class="hk-row">
        <span class="hk-k">主机</span>
        <span class="hk-v mono">{{ mismatch.host }}:{{ mismatch.port }}</span>
      </div>
      <div class="hk-row">
        <span class="hk-k">已保存</span>
        <span class="hk-v mono fp">{{ mismatch.storedFingerprint }}</span>
      </div>
      <div class="hk-row">
        <span class="hk-k">本次提供</span>
        <span class="hk-v mono fp">{{ mismatch.fingerprint }}</span>
      </div>
      <p class="hk-note">
        可能原因：服务器重装、密钥轮换，或中间人攻击。确认无误后才能重新信任。
        旧记录来自系统 ~/.ssh/known_hosts 时，应用不会改动该文件，只在自己的记录里覆盖它。
      </p>
    </div>
    <div class="hk-foot">
      <button class="btn-ghost btn-tiny" @click="emit('dismissMismatch')">取消</button>
      <button class="btn-danger btn-tiny" @click="emit('forget')">信任新指纹并重连</button>
    </div>
  </ModalDialog>
</template>
