<script setup lang="ts">
import { Monitor, Moon, Sun } from "lucide-vue-next";
import { useSettingsStore } from "@/stores/settings";
import ToggleSwitch from "@/components/common/ToggleSwitch.vue";

const settingsStore = useSettingsStore();

const themeOptions = [
  { id: "dark", label: "深色", icon: Moon },
  { id: "light", label: "浅色", icon: Sun },
  { id: "system", label: "跟随系统", icon: Monitor },
] as const;

async function update<K extends keyof typeof settingsStore.settings>(
  key: K,
  value: (typeof settingsStore.settings)[K]
) {
  await settingsStore.patch({ [key]: value });
}
</script>

<template>
  <div class="gda-settings-page">
    <div class="gda-settings-header">
      <div>
        <h2 class="gda-settings-title">外观与对话显示</h2>
        <p class="gda-settings-desc">
          调整工作台主题、字号比例、信息密度以及对话流中的折叠与发送习惯。
        </p>
      </div>
    </div>

    <section class="gda-settings-section">
      <div class="gda-settings-section-title">界面外观</div>
      <div class="gda-settings-group">
        <div class="gda-settings-row">
          <div class="gda-settings-row-info">
            <div class="gda-settings-row-title">主题模式</div>
            <div class="gda-settings-row-sub">
              支持亮/暗双主题或自动同步 Windows 系统外观
            </div>
          </div>
          <div class="gda-segmented">
            <button
              v-for="opt in themeOptions"
              :key="opt.id"
              type="button"
              class="gda-segmented-item"
              :class="{ 'is-active': settingsStore.settings.theme === opt.id }"
              @click="update('theme', opt.id)"
            >
              <component :is="opt.icon" class="w-3.5 h-3.5 shrink-0" />
              <span>{{ opt.label }}</span>
            </button>
          </div>
        </div>

        <div class="gda-settings-row">
          <div class="gda-settings-row-info">
            <div class="gda-settings-row-title">界面字号缩放</div>
            <div class="gda-settings-row-sub">
              在高分屏或近距阅读时微调全局排版尺寸
            </div>
          </div>
          <div class="flex items-center gap-3 shrink-0 w-56">
            <input
              type="range"
              min="0.9"
              max="1.2"
              step="0.05"
              class="flex-1 cursor-pointer"
              style="accent-color: var(--ds-purple)"
              :value="settingsStore.settings.fontScale"
              @input="
                update(
                  'fontScale',
                  Number(($event.target as HTMLInputElement).value)
                )
              "
            />
            <span class="gda-badge gda-badge-mono tabular-nums w-12 justify-center">
              {{ Math.round(settingsStore.settings.fontScale * 100) }}%
            </span>
          </div>
        </div>

        <div class="gda-settings-row">
          <div class="gda-settings-row-info">
            <div class="gda-settings-row-title">信息密度</div>
            <div class="gda-settings-row-sub">
              紧凑模式适合大屏日志分析与多轮工具调用审查
            </div>
          </div>
          <div class="gda-segmented">
            <button
              type="button"
              class="gda-segmented-item"
              :class="{
                'is-active': settingsStore.settings.density === 'comfortable',
              }"
              @click="update('density', 'comfortable')"
            >
              舒适
            </button>
            <button
              type="button"
              class="gda-segmented-item"
              :class="{
                'is-active': settingsStore.settings.density === 'compact',
              }"
              @click="update('density', 'compact')"
            >
              紧凑
            </button>
          </div>
        </div>
      </div>
    </section>

    <section class="gda-settings-section">
      <div class="gda-settings-section-title">对话与输入行为</div>
      <div class="gda-settings-group">
        <div class="gda-settings-row">
          <div class="gda-settings-row-info">
            <div class="gda-settings-row-title">自动折叠思考过程</div>
            <div class="gda-settings-row-sub">
              推理模型完成思考后自动收起推理过程，保持正文清爽
            </div>
          </div>
          <ToggleSwitch
            :model-value="settingsStore.settings.autoCollapseThinking"
            aria-label="自动折叠思考过程"
            @update:model-value="update('autoCollapseThinking', $event)"
          />
        </div>

        <div class="gda-settings-row">
          <div class="gda-settings-row-info">
            <div class="gda-settings-row-title">自动折叠已完成工具组</div>
            <div class="gda-settings-row-sub">
              连续文件检索、编辑与命令执行完成后聚合为单行摘要
            </div>
          </div>
          <ToggleSwitch
            :model-value="settingsStore.settings.autoCollapseSettledGroups"
            aria-label="自动折叠已完成工具组"
            @update:model-value="update('autoCollapseSettledGroups', $event)"
          />
        </div>

        <div class="gda-settings-row">
          <div class="gda-settings-row-info">
            <div class="gda-settings-row-title">回车键直接发送消息</div>
            <div class="gda-settings-row-sub">
              开启时按 Shift + Enter 换行；关闭后改为 Ctrl + Enter 发送
            </div>
          </div>
          <ToggleSwitch
            :model-value="settingsStore.settings.sendOnEnter"
            aria-label="回车键直接发送消息"
            @update:model-value="update('sendOnEnter', $event)"
          />
        </div>

        <div class="gda-settings-row">
          <div class="gda-settings-row-info">
            <div class="gda-settings-row-title">上下文用量显示方式</div>
            <div class="gda-settings-row-sub">
              在输入框工具栏中显示已占用百分比或剩余上下文额度
            </div>
          </div>
          <div class="gda-segmented">
            <button
              type="button"
              class="gda-segmented-item"
              :class="{
                'is-active':
                  settingsStore.settings.contextDisplayMode === 'used',
              }"
              @click="update('contextDisplayMode', 'used')"
            >
              已用占比
            </button>
            <button
              type="button"
              class="gda-segmented-item"
              :class="{
                'is-active':
                  settingsStore.settings.contextDisplayMode === 'remaining',
              }"
              @click="update('contextDisplayMode', 'remaining')"
            >
              剩余额度
            </button>
          </div>
        </div>
      </div>
    </section>
  </div>
</template>
