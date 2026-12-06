<script setup lang="ts">
import { ArrowRight, Code2, Cpu, Gamepad2, Terminal } from "lucide-vue-next";

defineProps<{
  projectName?: string | null;
  engineHint?: string | null;
}>();

const emit = defineEmits<{
  pickPrompt: [prompt: string];
}>();

const starterItems = [
  {
    title: "排查 Unity / URP 渲染与 C# 性能",
    desc: "扫描工程脚本、查找 GC Alloc 热点或 Shader 编译报错",
    prompt:
      "帮我扫描当前游戏工程的脚本目录，总结项目架构并指出潜在的 Update/GC 性能热点。",
    icon: Gamepad2,
  },
  {
    title: "审查 Git 改动并生成安全补丁",
    desc: "查看工作区 Diff，检查空引用、资源泄漏与构建回归",
    prompt:
      "检查当前工作区的 git status 和 diff，帮我做一次代码审查并列出需要修复的风险点。",
    icon: Code2,
  },
  {
    title: "运行构建命令与自动化测试",
    desc: "通过 Windows PowerShell 执行 dotnet / cargo / python 工具链",
    prompt:
      "运行项目构建或测试命令，如果有编译错误请帮我定位并给出最小修改方案。",
    icon: Terminal,
  },
  {
    title: "通过 MCP 联动 Unity / Blender / Unreal",
    desc: "调用已连接的引擎 MCP 工具检查场景层级、资产或导出模型",
    prompt:
      "列出当前可用的 MCP 工具，并告诉我可以直接在引擎中执行哪些操作。",
    icon: Cpu,
  },
];
</script>

<template>
  <div class="flex-1 flex flex-col items-center justify-center px-6 py-8">
    <div class="max-w-2xl w-full space-y-7">
      <div class="space-y-1.5">
        <h1
          class="text-xl font-semibold tracking-tight"
          style="color: var(--ds-text-primary)"
        >
          {{
            projectName
              ? `${projectName} · 准备就绪`
              : "今天想推进哪个游戏开发任务？"
          }}
        </h1>
        <p class="text-xs leading-relaxed" style="color: var(--ds-text-muted)">
          {{
            projectName
              ? `已关联本地 ${engineHint ?? "generic"} 工程，可直接检索代码、审查 Diff、运行 PowerShell 或调用引擎 MCP。`
              : "支持 BYOK 推理模型、工作区安全读写、PowerShell ConPTY 终端、Skills 与游戏引擎 MCP。"
          }}
        </p>
      </div>

      <div
        class="rounded-xl border divide-y overflow-hidden"
        style="
          background: var(--ds-bg-secondary);
          border-color: var(--ds-border-default);
        "
      >
        <button
          v-for="item in starterItems"
          :key="item.title"
          type="button"
          class="starter-row group"
          @click="emit('pickPrompt', item.prompt)"
        >
          <component
            :is="item.icon"
            class="w-4 h-4 shrink-0"
            style="color: var(--ds-text-secondary)"
          />
          <div class="min-w-0 flex-1 text-left">
            <div
              class="text-sm font-medium truncate"
              style="color: var(--ds-text-primary)"
            >
              {{ item.title }}
            </div>
            <div
              class="text-xs truncate mt-0.5"
              style="color: var(--ds-text-muted)"
            >
              {{ item.desc }}
            </div>
          </div>
          <ArrowRight
            class="w-3.5 h-3.5 shrink-0 opacity-0 -translate-x-1 group-hover:opacity-100 group-hover:translate-x-0 transition-all duration-150"
            style="color: var(--ds-text-secondary)"
          />
        </button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.starter-row {
  width: 100%;
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 12px 16px;
  border: none;
  background: transparent;
  white-space: normal;
  transition: background-color 140ms var(--ease-out-expo);
}

.starter-row + .starter-row {
  border-top: 1px solid var(--ds-border-default);
}

.starter-row:hover {
  background: var(--ds-bg-hover);
}
</style>
