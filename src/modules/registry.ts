import type { Component } from "vue";
import { Bot, Home, Workflow } from "lucide-vue-next";

export type WorkspaceModuleId = "chat" | "bots" | "workflow";

export interface WorkspaceModuleDef {
  id: WorkspaceModuleId;
  label: string;
  description: string;
  icon: Component;
  shortcut: string;
  /** Whether the titlebar sidebar/workpanel toggles apply to this module. */
  hasChatPanes?: boolean;
}

export const WORKSPACE_MODULES: WorkspaceModuleDef[] = [
  {
    id: "chat",
    label: "对话工作台",
    description: "面向游戏开发的多会话对话、文件预览、代码变更审查与集成终端",
    icon: Home,
    shortcut: "Ctrl+1",
    hasChatPanes: true,
  },
  {
    id: "bots",
    label: "智能 Bot",
    description: "常驻型专职助手：独立人格与记忆、待办队列、定时巡检与外部事件唤醒",
    icon: Bot,
    shortcut: "Ctrl+2",
  },
  {
    id: "workflow",
    label: "工作流画布",
    description: "类 ComfyUI 节点式可视化编排画布，串联模型、技能、引擎工具与审批节点",
    icon: Workflow,
    shortcut: "Ctrl+3",
  },
];

export function getWorkspaceModule(id: WorkspaceModuleId): WorkspaceModuleDef {
  return (
    WORKSPACE_MODULES.find((m) => m.id === id) ?? WORKSPACE_MODULES[0]
  );
}
