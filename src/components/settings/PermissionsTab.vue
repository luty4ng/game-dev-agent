<script setup lang="ts">
import { Check } from "lucide-vue-next";
import { useSettingsStore } from "@/stores/settings";
import ToggleSwitch from "@/components/common/ToggleSwitch.vue";
import type { PermissionMode } from "@/types/api";

const settingsStore = useSettingsStore();

const modes: Array<{ id: PermissionMode; title: string; desc: string }> = [
  {
    id: "ask",
    title: "每次询问（默认安全）",
    desc: "只读查询自动放行；文件写入、终端命令与非只读引擎操作均需内联审批确认。",
  },
  {
    id: "accept_edits",
    title: "自动编辑（高效开发）",
    desc: "工作区内读取与文件编辑自动放行；终端命令与高危引擎操作仍需确认。",
  },
  {
    id: "auto",
    title: "全自动执行",
    desc: "除高危破坏黑名单外全部自动执行，适合受控沙盒或快速构建排查。",
  },
];
</script>

<template>
  <div class="gda-settings-page">
    <div class="gda-settings-header">
      <div>
        <h2 class="gda-settings-title">助手与权限策略</h2>
        <p class="gda-settings-desc">
          配置新建会话默认的三级权限模式、单轮步数上限、上下文自动压缩阈值与默认命令行终端。
        </p>
      </div>
    </div>

    <section class="gda-settings-section">
      <div class="gda-settings-section-title">默认权限模式</div>
      <div class="gda-settings-group">
        <button
          v-for="m in modes"
          :key="m.id"
          type="button"
          class="mode-option-row"
          :class="{
            'is-active': settingsStore.settings.defaultPermissionMode === m.id,
          }"
          @click="settingsStore.patch({ defaultPermissionMode: m.id })"
        >
          <div class="min-w-0 flex-1 text-left">
            <div class="text-sm font-medium">{{ m.title }}</div>
            <div
              class="text-xs mt-0.5 whitespace-normal leading-relaxed"
              style="color: var(--ds-text-muted)"
            >
              {{ m.desc }}
            </div>
          </div>
          <span
            class="w-5 h-5 rounded-full flex items-center justify-center shrink-0 border transition-colors"
            :style="{
              borderColor:
                settingsStore.settings.defaultPermissionMode === m.id
                  ? 'var(--ds-purple)'
                  : 'var(--ds-border-strong)',
              background:
                settingsStore.settings.defaultPermissionMode === m.id
                  ? 'var(--ds-purple)'
                  : 'transparent',
              color: '#ffffff',
            }"
          >
            <Check
              v-if="settingsStore.settings.defaultPermissionMode === m.id"
              class="w-3 h-3"
            />
          </span>
        </button>
      </div>
    </section>

    <section class="gda-settings-section">
      <div class="gda-settings-section-title">执行环境与保护阈值</div>
      <div class="gda-settings-group">
        <div class="gda-settings-row">
          <div class="gda-settings-row-info">
            <div class="gda-settings-row-title">默认命令行终端</div>
            <div class="gda-settings-row-sub">
              用于助手命令执行与右侧工作面板集成终端
            </div>
          </div>
          <select
            class="gda-select w-56 shrink-0"
            :value="settingsStore.settings.preferredShell"
            @change="
              settingsStore.patch({
                preferredShell: ($event.target as HTMLSelectElement).value,
              })
            "
          >
            <option value="pwsh">PowerShell 7（不可用时自动回退）</option>
            <option value="powershell">Windows 自带 PowerShell</option>
            <option value="cmd">命令提示符</option>
          </select>
        </div>

        <div class="gda-settings-row">
          <div class="gda-settings-row-info">
            <div class="gda-settings-row-title">单轮最大工具步数</div>
            <div class="gda-settings-row-sub">
              防止异常任务无限循环（建议 20–50）
            </div>
          </div>
          <input
            type="number"
            min="5"
            max="100"
            class="gda-input w-24 text-right font-mono tabular-nums shrink-0"
            :value="settingsStore.settings.maxAgentSteps"
            @change="
              settingsStore.patch({
                maxAgentSteps: Number(($event.target as HTMLInputElement).value),
              })
            "
          />
        </div>

        <div class="gda-settings-row">
          <div class="gda-settings-row-info">
            <div class="gda-settings-row-title">自动上下文压缩阈值</div>
            <div class="gda-settings-row-sub">
              上下文占用超过该比例时自动生成摘要并归档较早消息
            </div>
          </div>
          <div class="flex items-center gap-3 shrink-0 w-52">
            <input
              type="range"
              min="0.5"
              max="0.95"
              step="0.05"
              class="flex-1 cursor-pointer"
              style="accent-color: var(--ds-purple)"
              :value="settingsStore.settings.autoCompactThreshold"
              @change="
                settingsStore.patch({
                  autoCompactThreshold: Number(
                    ($event.target as HTMLInputElement).value
                  ),
                })
              "
            />
            <span class="gda-badge gda-badge-mono tabular-nums w-12 justify-center">
              {{ Math.round(settingsStore.settings.autoCompactThreshold * 100) }}%
            </span>
          </div>
        </div>

        <div class="gda-settings-row">
          <div class="gda-settings-row-info">
            <div class="gda-settings-row-title">接口请求最大重试次数</div>
            <div class="gda-settings-row-sub">
              遇到限流或网关波动（429 / 502 / 503）时自动退避重试
            </div>
          </div>
          <input
            type="number"
            min="0"
            max="5"
            class="gda-input w-24 text-right font-mono tabular-nums shrink-0"
            :value="settingsStore.settings.providerMaxRetries"
            @change="
              settingsStore.patch({
                providerMaxRetries: Number(
                  ($event.target as HTMLInputElement).value
                ),
              })
            "
          />
        </div>

        <div class="gda-settings-row">
          <div class="gda-settings-row-info">
            <div class="gda-settings-row-title">关闭窗口时最小化到系统托盘</div>
            <div class="gda-settings-row-sub">
              保持本地服务与后台扩展连接常驻，点击右下角托盘图标随时唤出
            </div>
          </div>
          <ToggleSwitch
            :model-value="settingsStore.settings.closeToTray"
            aria-label="关闭窗口时最小化到系统托盘"
            @update:model-value="settingsStore.patch({ closeToTray: $event })"
          />
        </div>
      </div>
    </section>
  </div>
</template>

<style scoped>
.mode-option-row {
  width: 100%;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
  padding: 13px 16px;
  border: none;
  background: transparent;
  color: var(--ds-text-primary);
  transition: background-color 140ms var(--ease-out-expo);
}

.mode-option-row + .mode-option-row {
  border-top: 1px solid var(--ds-border-default);
}

.mode-option-row:hover {
  background: var(--ds-bg-hover);
}

.mode-option-row.is-active {
  background: var(--ds-bg-active);
}
</style>
