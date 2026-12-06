<script setup lang="ts">
const shortcuts = [
  { keys: ["Ctrl", "1–3"], action: "切换左侧功能模块（对话工作台 / 智能 Bot / 工作流画布）" },
  { keys: ["Ctrl", "N"], action: "新建对话会话" },
  { keys: ["Ctrl", "B"], action: "展开 / 收起左侧边栏" },
  { keys: ["Ctrl", "J"], action: "展开 / 收起右侧工作面板" },
  { keys: ["Ctrl", "F"], action: "在当前会话中搜索消息内容" },
  { keys: ["Ctrl", ","], action: "打开设置中心" },
  { keys: ["Esc"], action: "停止当前生成 / 关闭弹窗或搜索栏" },
  { keys: ["Enter"], action: "发送消息（Shift + Enter 换行，可在外观中切换）" },
  { keys: ["/"], action: "行首唤出技能与内置斜杠命令菜单" },
  { keys: ["@"], action: "快速引用当前游戏工程中的工作区文件" },
];
</script>

<template>
  <div class="gda-settings-page">
    <div class="gda-settings-header">
      <div>
        <h2 class="gda-settings-title">快捷键一览</h2>
        <p class="gda-settings-desc">
          面向 Windows 桌面高频开发与排障流程的键盘导航快捷键。
        </p>
      </div>
    </div>

    <section class="gda-settings-section">
      <div class="gda-settings-section-title">全局与编辑</div>
      <div class="gda-settings-group">
        <div
          v-for="item in shortcuts"
          :key="item.action"
          class="gda-settings-row"
        >
          <span class="text-sm" style="color: var(--ds-text-primary)">
            {{ item.action }}
          </span>
          <div class="flex items-center gap-1 shrink-0">
            <kbd
              v-for="k in item.keys"
              :key="k"
              class="keycap"
            >
              {{ k }}
            </kbd>
          </div>
        </div>
      </div>
    </section>
  </div>
</template>

<style scoped>
.keycap {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-width: 24px;
  height: 22px;
  padding: 0 7px;
  border-radius: var(--radius-3xs);
  border: 1px solid var(--ds-border-strong);
  background: var(--ds-bg-tertiary);
  color: var(--ds-text-primary);
  font-family: var(--font-mono);
  font-size: 11px;
  font-weight: 500;
  white-space: nowrap;
}
</style>
