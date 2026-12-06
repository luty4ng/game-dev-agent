# GameDev Agent v2 多模块演进执行规划（模块框架 · 智能 Bot · 可视化工作流画布）

> **文档状态**：已定稿（Round 1 + Round 2 全部 9 项决策确认完毕，进入执行阶段）  
> **对齐基线**：复用 v1 既有技术栈（Rust + Tauri 2 + `poem` + `sqlx` SQLite WAL + `RuntimeStore`/Redis + `async-openai` + `rmcp` + Vue 3 + Pinia + Tailwind CSS v4），不引入 Node/Python Sidecar 跑核心循环。

### 已锁定决策（Q1–Q9）
1. **Q1 Bot 首版交互与通道**：应用内原生工作台（独立 Bot 列表 + `SOUL.md`/`MEMORY.md` + 6 态 `needs_you` 收件箱 + 托盘提醒）+ 本地 Cron 定时 + 通用本地 Webhook；外部 IM 渠道按需扩展。
2. **Q2 Bot 工作区隔离**：默认直连已有工程目录 + `RuntimeStore` 写锁保护，避免 Unity/UE 工程重复编译缓存。
3. **Q3 工作流画布底座**：`@vue-flow/core` + 自定义 ComfyUI 风格强类型端口节点与暗色点阵画布。
4. **Q4 工作流执行语义**：Rust DAG 拓扑并发执行 + SSE 逐节点实时状态高亮 + 条件分支 + `ForEach` 批处理 + 人工审批暂停/恢复 + 节点级有限重试。
5. **Q5 交付顺序**：W1 智能 Bot → W3 工作流画布 → W4 Bot 触发器直调工作流联动 → 全量打包 EXE。
6. **Q6 Bot 人格与记忆落盘**：默认存 `%APPDATA%\GameDevAgent\bots\<bot_id>\`，支持可选绑定项目内 `.agents/bots/<name>/`。
7. **Q7 后台唤醒提醒**：左侧 Rail 未读数字角标 + 系统通知（支持单 Bot 静音），不强抢焦点。
8. **Q8 画布节点形态与首期 10 类节点**：画布内紧凑节点卡片 + 右侧属性与运行检查器；锁定 10 个核心游戏研发节点。
9. **Q9 工作流持久化与零密钥分享**：SQLite 存列表与运行快照 + `.gda-flow.json` 导入导出（零明文密钥）。

---

## 1. 背景与总体蓝图

v1 已交付「对话工作台」（左侧项目/会话 + 中央流式富文本对话 + 右侧文件/变更/终端 WorkPanel）。随着后续功能扩展，单一三栏壳已无法承载长周期后台助手与可视化流水线编排。

本次演进采用类似最新版 Codex 桌面端的 **最左侧固定 Activity Rail（模块导航轨）+ 多模块工作区壳**：

```text
┌────┬───────────────────────────────────────────────────────────────┐
│ 🏠 │ 模块 1：对话工作台（默认首项，复用现有三栏工作台，切换保活）         │
│ 🤖 │ 模块 2：智能 Bot（对标本地 Orca Bot / GrokBot 常驻专职助手）       │
│ 🔀 │ 模块 3：工作流画布（对标 ComfyUI 节点式 DAG 编排与执行）            │
│ ── │                                                               │
│ ✨ │ 快捷入口：技能库 / 扩展与引擎 / 设置中心（以及未来可扩展模块位）      │
└────┴───────────────────────────────────────────────────────────────┘
```

### 阶段划分（遵循 Ponytail 最小闭环原则）
- **Phase 0（已完成）**：最左侧 `ActivityRail` + 声明式模块注册表 `src/modules/registry.ts` + 保活切换壳（`v-show` 保留对话流与 ConPTY 终端）+ `Ctrl+1/2/3` 快捷键。
- **Phase 1（Grill Me 确认后实施）**：**智能 Bot 模块**（Rust 后端 `gda-bots` + 定时/事件调度器 + 前端 Bot 工作台）。
- **Phase 2（Grill Me 确认后实施）**：**可视化工作流画布模块**（Rust 后端 `gda-workflow` DAG 执行引擎 + 前端节点画布 + 游戏开发专有节点库）。

---

## 2. 本地 Orca 最新版 Bot 架构深度解析（实测证据）

通过对本机已安装 Orca（`%LOCALAPPDATA%\Programs\orca\resources\app.asar` 与 `orca --help`、`orca bot --help`）的静态与 CLI 协议分析，Orca 将 Bot 抽象为**「具备人格、记忆、待办队列与多渠道触发器的常驻数字同事」**，而非普通聊天窗口。核心设计如下：

| 维度 | 本地 Orca 真实实现机制 | 对 GameDev Agent 的借鉴与取舍 |
| --- | --- | --- |
| **身份与家目录（Bot Home）** | 每个 Bot 拥有独立文件夹，核心状态直接以透明可读的 Markdown 落盘：`SOUL.md`（职责、说话风格、绝对禁区）与 `MEMORY.md`（带锚点/行类型的结构化长期记忆）。 | **强烈保留**：游戏开发者习惯直接读写 Markdown；将每个 Bot 的 `SOUL.md` + `MEMORY.md` 存在 `%APPDATA%\GameDevAgent\bots\<bot_id>\`（或项目 `.agents/bots/<name>/`），可被版本控制与直接编辑。 |
| **工作项队列（Items / Needs You）** | 内置 6 态任务队列：`planned` / `working` / `waiting` / `needs_you` / `done` / `canceled`，支持 `doneMeans`（验收标准）、`snoozedUntil`（延后提醒）以及超时停滞告警。 | **强烈保留**：非常适合异步游戏研发任务（如夜间 Unity 打包、Crash 定位、资产合规扫描），完成或卡住时把需要主人拍板的项推到 `needs_you` 收件箱并点亮左侧 Rail 红点。 |
| **唤醒源（Triggers & Automations）** | 支持三种唤醒：① 周期 Cron / 一次性定时（`--once --by`）；② 外部事件（Slack `@mention`/消息/表情、GitHub PR/Issue/CI 失败、Linear、Gmail/Calendar）；③ Webhook。 | **按需裁剪**：v2 第一版优先支持 **本地 Cron 定时 + 本地文件/Git/Webhook 触发 + 手动唤醒**，IM 渠道按 Grill Me 决策选择性接入（如飞书 / 企微 / QQ / Discord / Telegram / Slack）。 |
| **回复与交互（`bot reply`）** | 除纯文本外，支持 `--file` 附件、`--choice` 交互按钮（用户点选即回传下一轮上下文）、`--card-file` 结构化卡片（表格/指标/图片）与 `--note` 代码行内批注。 | **本地原生化**：在应用内 Bot 聊天/收件箱中直接渲染交互式选择按钮与结构化卡片，若接入外部 IM 则通过适配器映射为对应平台卡片。 |
| **工具与隔离** | 每个 Bot 可独立绑定项目目录、默认模型、启用技能、允许使用的 MCP 工具以及权限级别。 | **直接复用 v1**：直接复用 `AgentRunner`、`SqliteStore`、`KeyringSecretStore`、`McpManager` 与 `gda-tools`，零重复造轮子。 |

---

## 3. 模块二：智能 Bot 模块执行方案

### 3.1 后端设计（新增轻量化 `crates/gda-bots` 或模块内聚于 `gda-agent` + `gda-server`）
1. **数据模型（SQLite 迁移 `0002_bots.sql`）**：
   - `bots`：`id`, `name`, `avatar`, `role_tag`, `project_id`, `provider_id`, `model_id`, `permission_mode`, `home_dir`, `enabled_skills_json`, `enabled_mcp_json`, `enabled`, `created_at`, `updated_at`
   - `bot_items`：`id`, `bot_id`, `title`, `description`, `done_means`, `status`（`planned|working|waiting|needs_you|done|canceled`）, `snoozed_until`, `session_id`, `links_json`, `last_activity_at`, `created_at`, `updated_at`
   - `bot_triggers`：`id`, `bot_id`, `kind`（`cron|once|webhook|file_watch|im_channel`）, `config_json`, `prompt_template`, `enabled`, `last_fired_at`, `next_fire_at`
   - `bot_runs`：`id`, `bot_id`, `trigger_id`, `item_id`, `session_id`, `status`, `summary`, `started_at`, `finished_at`
2. **Bot Home 文件管理**：
   - 创建 Bot 时自动初始化 `SOUL.md` 与 `MEMORY.md`；每次 Bot 唤醒执行时，将 `SOUL.md` + 精简 `MEMORY.md` + 当前 `bot_item` 上下文拼入 System Prompt。
   - 提供内置工具 `bot_memory_append`、`bot_item_update`、`bot_ask_user_choice`（让 Bot 自主更新记忆、流转任务状态或在需要主人决策时挂载 `needs_you` 选项卡片）。
3. **后台调度器（Rust `tokio` 常驻任务）**：
   - 每 15–30s 扫描到期 `cron` / `once` 触发器；通过 `RuntimeStore` 锁防重入；复用现有 `AgentRunner::start_run` 执行。
   - 若开启「关闭窗口最小化到托盘」，Bot 调度器与本地 Webhook 监听可持续在后台运行，遇 `needs_you` 弹出 Windows 桌面通知或点亮左侧 Rail 徽标。
4. **预置游戏开发 Bot 模板（可选一键创建，不强制默认写入）**：
   - `构建与编译守护 Bot`（定时或手动跑 Unity/UE/Cargo 检查并汇总报错）
   - `美术资产规范审查 Bot`（检查贴图尺寸/命名/Prefab 丢失引用）
   - `代码与数值表巡检 Bot`（对比 Git 变更、定位数值异常与回归风险）

### 3.2 前端设计（Bot 工作台）
采用清晰的两栏 + 详情抽屉结构，保持与对话工作台一致的 PI-Desktop 质感：
- **左栏（Bot 列表 + 全局「需你处理」收件箱）**：顶部聚合所有 Bot 的 `needs_you` 计数入口，下方列出全部 Bot（显示运行状态绿点 / 休眠态 / 绑定工程）。
- **主区（选中 Bot 后 4 个顶部子视图）**：
  1. **待办与对话（工作流收件箱）**：展示 `进行中 / 需你处理 / 待规划 / 已完成` 卡片，点开任意 Item 可直接查看执行会话与交互按钮并回复；底部也可直接向该 Bot 派发新任务。
  2. **人格与记忆（SOUL & MEMORY）**：双栏或切换编辑 `SOUL.md` 与 `MEMORY.md`，保存即实时生效。
  3. **触发器与渠道**：管理定时计划（可视化 Cron 预设）、本地 Webhook 地址及外部 IM 连接器（密钥全部存入 Windows 凭据管理器）。
  4. **能力与权限**：绑定工程、模型、技能子集、MCP 工具白名单及权限等级。

---

## 4. 模块三：可视化工作流画布模块执行方案（对标 ComfyUI）

### 4.1 核心定位：面向游戏研发的强类型 DAG 节点画布
相比通用流程图，ComfyUI 的精髓在于 **「输入/输出强类型端口 + 直观数据流连线 + 逐节点实时执行高亮 + 一键复跑/参数微调 + JSON 导出分享」**。将其落到游戏研发场景，核心价值是把高频多步管线固化为可重复、可审查的节点图（例如：`读取策划表 → LLM 生成配置与 C# 结构 → 写入工程 → 触发 Unity 编译检查 → 失败自动回炉修复 / 成功输出报告`）。

### 4.2 画布前端选型（已锁定）
- **锁定方案：`@vue-flow/core`**（Vue 3 原生生态，内置缩放/平移/框选/小地图/吸附/自定义 Vue 节点卡片与动画边，与 Tailwind CSS v4 及 PI-Desktop 暗亮 Token 无缝融合，代码量最小，符合 Ponytail 原则）。

### 4.3 节点类型体系（Ports & Nodes）
1. **端口数据类型（连线配色区分 + 连线时自动类型校验）**：
   - `TEXT`（文本/提示词）· `JSON`（结构化数据）· `FILES`（文件列表/路径）· `IMAGE`（图片/截图）· `DIFF`（代码补丁）· `BOOL`（条件布尔）· `ANY`（通配）
2. **首期核心节点族（控制在 10–12 个高复用节点，避免臃肿）**：
   - **输入 / 输出类**：`文本输入`、`文件/目录选择器`、`结果预览与导出`
   - **AI 与代理类**：`模型对话节点（单次 LLM）`、`自主 Agent 节点（复用 AgentRunner + 指定技能/步数上限）`、`结构化提取节点（JSON Schema）`
   - **游戏开发工具类**：`读写工程文件`、`命令行脚本节点（PowerShell/Python）`、`MCP 工具调用节点（直连 Unity / Blender / Unreal 工具）`
   - **流程控制类**：`条件分支（If/Switch）`、`列表批处理（ForEach，如批量处理多张贴图/脚本）`、`人工审批门（Approval Gate，暂停等待确认或修改参数后继续）`

### 4.4 Rust DAG 执行引擎（`crates/gda-workflow`）
1. **图结构与校验**：
   - 序列化为版本化 JSON（`schemaVersion: 1`, `nodes[]`, `edges[]`, `viewport`），持久化在 SQLite `workflows` 与 `workflow_runs` / `workflow_node_runs` 表中。
   - 执行前做拓扑排序、环路检测（有界循环仅允许通过专用 `ForEach` / `Retry` 属性配置，防止死循环）与必填端口校验。
2. **并发与流式执行**：
   - 按拓扑层级用 `tokio::task::JoinSet` 并行执行无依赖的同层节点，受全局并发上限与单节点超时约束。
   - 通过 `poem` SSE（`GET /api/v1/workflow-runs/:run_id/events`）实时推送：`node_queued` / `node_started` / `node_progress` / `node_waiting_approval` / `node_succeeded` / `node_failed` / `run_finished`。
   - 前端画布节点边框随状态动态高亮（呼吸运行态、绿色完成态、琥珀审批态、红色报错态），点击节点在右侧检查器直接查看输入/输出/耗时/Token 消耗。
3. **复用与联动**：
   - **一键「从当前对话沉淀为工作流」** / **Bot 触发器直接调用指定工作流**，把「对话工作台 → 工作流画布 → 智能 Bot」三者打通成闭环！

---

## 5. 里程碑与质量门禁

| 里程碑 | 交付内容 | 验收标准 |
| --- | --- | --- |
| **W0（已完成）** | 左侧 `ActivityRail` + `src/modules/registry.ts` + 保活切换壳 + 两个占位工作区 | `pnpm typecheck && pnpm build` + `impeccable detect` 零报错 |
| **W1（Bot 核心闭环）** | SQLite `0002_bots` + Bot Home (`SOUL.md`/`MEMORY.md`) + 6 态 `Items` + 本地定时调度器 + Bot 工作台 UI | Rust 单元测试 + 前端可创建 Bot、编辑人格记忆、手动/定时唤醒并在 `needs_you` 卡片交互 |
| **W2（Bot 扩展通道）** | 按 Grill Me 选定的外部事件/IM 通道 + Windows 托盘通知与 Rail 红点 | 外部触发或本地 Webhook 可唤醒 Bot 并回写结果 |
| **W3（工作流画布核心）** | `crates/gda-workflow` DAG 引擎 + SSE 事件流 + 画布编辑器（缩放/连线/属性检查器/10 类核心节点/实时状态高亮/导入导出） | 可搭建并实际跑通「读取游戏工程文件 → LLM/Agent 处理 → MCP 或脚本验证 → 输出预览」完整管线 |
| **W4（三模块联动与打包）** | Bot 触发器绑定工作流 + 回归测试 + Windows Release EXE / NSIS 打包 | `cargo fmt` / `cargo clippy -D warnings` / `cargo test --workspace` / `pnpm typecheck && pnpm build` 全绿 |

---

## 6. 已闭环设计决策索引

全部 9 项设计分叉（Q1–Q9）均已确认锁定，详见文档顶部「已锁定决策（Q1–Q9）」。
