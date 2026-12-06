import type { WorkflowGraph, WorkflowNodeKind } from "@/types/v2";

export interface WorkflowNodeMeta {
  kind: WorkflowNodeKind;
  label: string;
  category: "输入与输出" | "模型与助手" | "工程与引擎" | "流程控制";
  accent: string;
  portIn: boolean;
  portOut: "single" | "branch" | "none";
  defaultConfig: Record<string, unknown>;
}

export const WORKFLOW_NODE_CATALOG: WorkflowNodeMeta[] = [
  {
    kind: "text_input",
    label: "文本输入",
    category: "输入与输出",
    accent: "#38bdf8",
    portIn: false,
    portOut: "single",
    defaultConfig: { text: "请分析当前游戏工程中的关键编译日志..." },
  },
  {
    kind: "file_picker",
    label: "文件选择器",
    category: "输入与输出",
    accent: "#38bdf8",
    portIn: false,
    portOut: "single",
    defaultConfig: { path: "README.md" },
  },
  {
    kind: "llm_chat",
    label: "模型对话",
    category: "模型与助手",
    accent: "#a855f7",
    portIn: true,
    portOut: "single",
    defaultConfig: {
      modelId: "",
      systemPrompt: "你是资深游戏开发工程师，请精准分析输入并输出结构化结论。",
      prompt: "{{input}}",
    },
  },
  {
    kind: "agent_task",
    label: "自主 Agent",
    category: "模型与助手",
    accent: "#a855f7",
    portIn: true,
    portOut: "single",
    defaultConfig: {
      modelId: "",
      prompt: "基于以下输入在当前工程中执行检索或修复：\n{{input}}",
    },
  },
  {
    kind: "json_extract",
    label: "结构化提取",
    category: "模型与助手",
    accent: "#22d3ee",
    portIn: true,
    portOut: "single",
    defaultConfig: { fieldPath: "" },
  },
  {
    kind: "file_io",
    label: "工程文件读写",
    category: "工程与引擎",
    accent: "#22c55e",
    portIn: true,
    portOut: "single",
    defaultConfig: { mode: "read", path: "", content: "{{input}}" },
  },
  {
    kind: "shell_cmd",
    label: "脚本命令",
    category: "工程与引擎",
    accent: "#22c55e",
    portIn: true,
    portOut: "single",
    defaultConfig: { command: "git status -s" },
  },
  {
    kind: "mcp_tool",
    label: "MCP 引擎工具",
    category: "工程与引擎",
    accent: "#22c55e",
    portIn: true,
    portOut: "single",
    defaultConfig: { toolName: "", argsJson: "{}" },
  },
  {
    kind: "condition_foreach",
    label: "条件分支 / 批处理",
    category: "流程控制",
    accent: "#f59e0b",
    portIn: true,
    portOut: "branch",
    defaultConfig: {
      mode: "condition",
      operator: "contains",
      matchValue: "error",
    },
  },
  {
    kind: "approval_output",
    label: "审批门 / 结果输出",
    category: "流程控制",
    accent: "#f59e0b",
    portIn: true,
    portOut: "single",
    defaultConfig: {
      requireApproval: true,
      approvalPrompt: "请审查上方节点输出，确认无误后放行：",
      template: "{{input}}",
    },
  },
];

export function getNodeMeta(kind: WorkflowNodeKind): WorkflowNodeMeta {
  return (
    WORKFLOW_NODE_CATALOG.find((n) => n.kind === kind) ??
    WORKFLOW_NODE_CATALOG[0]
  );
}

export const STARTER_WORKFLOW_TEMPLATES: Array<{
  name: string;
  description: string;
  graph: WorkflowGraph;
}> = [
  {
    name: "错误分流与人工审批流（示例）",
    description: "演示输入 → 条件分支 → 人工审批门，不消耗模型额度即可一键试跑",
    graph: {
      nodes: [
        {
          id: "node_input",
          kind: "text_input",
          label: "构建日志输入",
          position: { x: 40, y: 140 },
          config: { text: "Assets/Scripts/Player.cs(42): error CS0103: 未找到名称 JumpForce" },
          maxRetries: 0,
        },
        {
          id: "node_branch",
          kind: "condition_foreach",
          label: "检测编译错误",
          position: { x: 320, y: 140 },
          config: { mode: "condition", operator: "contains", matchValue: "error" },
          maxRetries: 0,
        },
        {
          id: "node_gate",
          kind: "approval_output",
          label: "人工审批修复方案",
          position: { x: 620, y: 60 },
          config: {
            requireApproval: true,
            approvalPrompt: "检测到编译报错，确认放行并生成最终报告？",
            template: "【需修复】{{input}}",
          },
          maxRetries: 0,
        },
        {
          id: "node_ok",
          kind: "approval_output",
          label: "正常通过输出",
          position: { x: 620, y: 240 },
          config: {
            requireApproval: false,
            template: "【构建健康】{{input}}",
          },
          maxRetries: 0,
        },
      ],
      edges: [
        {
          id: "e1",
          source: "node_input",
          sourceHandle: "out",
          target: "node_branch",
          targetHandle: "in",
          portType: "TEXT",
        },
        {
          id: "e2",
          source: "node_branch",
          sourceHandle: "true",
          target: "node_gate",
          targetHandle: "in",
          portType: "BOOL",
        },
        {
          id: "e3",
          source: "node_branch",
          sourceHandle: "false",
          target: "node_ok",
          targetHandle: "in",
          portType: "BOOL",
        },
      ],
    },
  },
  {
    name: "空白画布",
    description: "从零自由编排游戏研发流水线节点",
    graph: { nodes: [], edges: [] },
  },
];
