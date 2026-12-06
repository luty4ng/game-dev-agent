# GameDev Agent (v1) 完整制作方案

> **版本定位**：面向 Windows 桌面端的游戏开发 Agent 工作台（v1）  
> **技术栈**：Rust + Tauri 2 + `poem` + `async-openai` + SQLite + Redis（含内存降级） + Vite + TypeScript + Vue 3  
> **前端参考基线**：本地 `PI-Desktop v0.24.0` 核心工作台（视觉体系与功能完备性对齐）

---

## 1. 产品定位与核心决策汇总

以下决策经前期需求对齐全部锁定，后续实施团队 / Coding Agent **不得擅自变更核心技术栈与边界**：

| 维度 | 锁定决策 | 关键理由 |
| :--- | :--- | :--- |
| **目标平台** | Windows 桌面端（Win10/Win11 x64，WebView2） | 聚焦主流游戏开发桌面环境（Unity / Unreal / Blender 均以 Windows 为主力） |
| **游戏开发定位** | **引擎无关底座 + MCP 优先接入游戏引擎** | v1 做好通用代码/资产/终端/Diff 工作流，通过预置与可插拔 MCP 接入 Unity、Blender、Unreal 等，避免首版陷入多引擎私有协议泥潭 |
| **后端与 Agent 架构** | **纯 Rust 单进程宿主**：Tauri 2 内嵌 `poem` 本地 HTTP/SSE/WS 服务 + `async-openai` 实现可控 Agent Loop | 零 Node/Python Sidecar 打包负担；文件系统/ConPTY/MCP/SQLite/Redis 全部在同一 Rust 生态内低延迟协同 |
| **存储与运行时支撑** | **SQLite（持久化真源）+ 可配置外部 Redis（热态/流式事件/取消/缓存）+ 内置内存降级** | 满足 Redis 架构支撑要求，同时避免未启动本地 Redis/Docker/WSL 时桌面端白屏崩溃 |
| **BYOK 与模型协议** | 抽象统一 `LlmProvider` Trait；v1 用 `async-openai` 打通 **OpenAI 兼容协议（Chat Completions + Responses API + 自定义 BaseURL）**，预留原生 Anthropic / Gemini 适配器接口 | 一个协议覆盖 OpenAI、DeepSeek、OpenRouter、SiliconFlow、Ollama、vLLM 与各类中转站；API Key 经 Windows DPAPI / Keyring 加密存储 |
| **PI-Desktop 功能对齐边界** | **完整对齐核心工作台**：左栏项目/会话/分支/归档/搜索 + 中栏流式富文本对话/思考与工具折叠/审批/上下文压缩 + 底栏 Composer（模型/3 级权限/附件/Slash）+ 右栏 WorkPanel（文件树与预览/Diff Review/集成终端）+ 设置中心（BYOK/Skill/MCP/外观/权限/快捷键/系统） | v1 交付高完成度日常可用工作台；**明确延后至 v2**：实时语音(LiveVoice)、Computer Use、定时任务(Scheduled)、第三方 UI 插件宿主(Plugin Host)、跨端配置同步(Config Sync) |
| **Skill 与 MCP 标准** | 完全兼容 `SKILL.md`（全局 `~/.agents/skills` + 项目 `.agents/skills` + 从 Claude/Cursor/Codex 一键导入）+ 标准 MCP（`rmcp` 支持 `stdio` 与 `Streamable HTTP/SSE`，全局 + 项目双作用域，预置 Unity/Blender/Unreal MCP 模板） | 复用用户现有 Skill/MCP 生态，开箱即可连接游戏引擎 MCP |
| **前端技术与视觉风格** | **Vite + TypeScript + Vue 3 + Tailwind CSS v4 + Reka UI + Pinia + Shiki/KaTeX/Mermaid + CodeMirror 6 + xterm.js**；纯 CSS Design Tokens 高度还原 PI-Desktop 极简工作台质感 | 保证亮/暗双主题、高密度信息排版与组件交互细腻度达到 PI-Desktop 水准 |

---

## 2. 总体架构与进程拓扑

应用运行为**单个 Windows 桌面主进程（Tauri 2）**：
- **Tauri IPC**：仅负责原生桌面能力（无边框窗口控制、原生文件/文件夹选择框、系统托盘、DPAPI 凭据读写、获取内嵌 `poem` 服务端口与一次性鉴权 Token）。
- **内嵌 `poem` 本地服务（`127.0.0.1:<随机空闲端口或固定可配端口>`）**：承载全部业务 REST API、Agent 流式 SSE、WorkPanel 终端 WebSocket；使用独立 Cargo Workspace Crate 组织，支持脱离 Tauri 独立运行与集成测试，未来亦可供 CLI 或游戏引擎插件直连。

```mermaid
flowchart TB
    subgraph Frontend["Vue 3 + Vite + TypeScript (WebView2)"]
        UI["3-Pane Workbench: Sidebar / ChatSurface / WorkPanel"]
        Settings["Settings Dialog: BYOK / Skills / MCP / Appearance / System"]
        Pinia["Pinia Stores + SSE Client + xterm.js WS Client"]
        UI --> Pinia
        Settings --> Pinia
    end

    subgraph TauriHost["Tauri 2 Windows Host (src-tauri)"]
        IPC["Tauri IPC Commands (Window / Dialog / Tray / Keyring / Bootstrap)"]
        Poem["Embedded poem Server (127.0.0.1:port + Bearer Token)"]
    end

    subgraph CoreEngine["Rust Workspace Crates"]
        Agent["agent: Agent Loop State Machine & Compaction"]
        LLM["llm: LlmProvider Trait + async-openai (Chat / Responses)"]
        Tools["tools: FS / Search / Edit / Git / ConPTY Shell / Approval"]
        MCP["mcp: rmcp Client Manager (stdio + Streamable HTTP/SSE)"]
        Skills["skills: SKILL.md Scanner + Importer (Global & Project)"]
        Storage["storage: SQLite (sqlx) + RuntimeStore Trait (Redis / Memory Fallback)"]
    end

    subgraph External["External Services & Local Ecosystem"]
        Providers["BYOK LLM Endpoints (OpenAI / DeepSeek / OpenRouter / Ollama)"]
        GameMCP["Game Engine MCP Servers (UnityMCP / BlenderMCP / UnrealMCP)"]
        SQLiteFile[("SQLite DB (%APPDATA%/GameDevAgent/data.db)")]
        RedisSrv[("Redis (Optional Local/Docker/WSL)")]
        WorkspaceFS["Game Project Workspace (Assets / Source / Git)"]
    end

    Pinia -- "Native Desktop Calls" --> IPC
    Pinia -- "HTTP / SSE / WebSocket" --> Poem
    Poem --> Agent
    Poem --> Storage
    Poem --> Skills
    Poem --> MCP
    Poem --> Tools

    Agent --> LLM
    Agent --> Tools
    Agent --> MCP
    Agent --> Skills
    Agent --> Storage

    LLM --> Providers
    MCP --> GameMCP
    Tools --> WorkspaceFS
    Storage --> SQLiteFile
    Storage -. "Primary Hot Store (Fallback: DashMap + broadcast)" .-> RedisSrv
```

### 2.1 安全边界（本地端口防护）
- `poem` 仅绑定 `127.0.0.1`，启动时在内存中生成 256-bit 随机 `session_token`。
- 前端启动后通过 Tauri IPC `get_backend_bootstrap()` 获取 `{ baseUrl, token, redisStatus }`。
- 所有 `poem` 请求（含 SSE / WS）必须携带 `Authorization: Bearer <token>`（SSE/WS 可通过短时票据或 Header 校验），并严格校验 `Origin` 仅允许 Tauri WebView 源，防止本机其他网页跨站调用。

---

## 3. 仓库目录结构规划

采用 **Cargo Workspace（后端分层 Crate）+ 根目录前端（Vite + Vue 3）+ `src-tauri` 胶水层**结构，兼顾编译缓存速度与模块解耦：

```text
game-dev-agent/
├── AGENTS.md                        # 后续开发 Agent 执行规范与门禁
├── docs/
│   └── IMPLEMENTATION_PLAN.md       # 本文档
├── package.json                     # 前端依赖与脚本 (pnpm)
├── vite.config.ts
├── tsconfig.json
├── index.html
├── src/                             # Vue 3 + TypeScript 前端源码
│   ├── main.ts
│   ├── App.vue
│   ├── styles/
│   │   ├── tokens.css               # PI-Desktop 对齐 Design Tokens (light/dark/scale)
│   │   ├── base.css                 # Tailwind v4 + prose/thinking/composer 样式
│   │   └── themes.css               # 外观扩展变量（密度/字号/强调色）
│   ├── api/
│   │   ├── bootstrap.ts             # Tauri IPC 启动握手
│   │   ├── http.ts                  # poem REST 封装
│   │   ├── sse.ts                   # Agent Run 流式事件客户端（含断线重放）
│   │   └── terminalWs.ts            # ConPTY 终端 WebSocket 客户端
│   ├── stores/                      # Pinia Stores
│   │   ├── app.ts                   # 窗口状态、主题、语言、Redis 健康状态
│   │   ├── projects.ts              # 项目（工作区目录）列表与当前项目
│   │   ├── sessions.ts              # 会话树、分支、归档、搜索、批量操作
│   │   ├── chat.ts                  # 当前会话消息流、Tool 分组、审批队列、上下文占用
│   │   ├── workPanel.ts             # 右栏 Tab（Files / Review Diff / Terminal）
│   │   ├── providers.ts             # BYOK Provider 与模型列表
│   │   ├── capabilities.ts          # Skills 与 MCP 管理状态
│   │   └── settings.ts              # 偏好设置与快捷键
│   ├── components/
│   │   ├── layout/                  # TitlebarWin32, AppShell, SplitPane, LeftSidebar
│   │   ├── sidebar/                 # ProjectTree, SessionItem, SessionBranchMenu, BatchBar
│   │   ├── chat/                    # ChatSurface, MessageList, MarkdownRenderer, ThinkingBlock,
│   │   │                            # ToolCallGroup, ApprovalCard, TranscriptSearch, EmptyHero
│   │   ├── composer/                # ComposerShell, ModelPicker, PermissionPicker,
│   │   │                            # AttachmentBar, SlashCommandMenu, ContextUsagePill
│   │   ├── workpanel/               # WorkPanel, FileTree, FilePreviewEditor, DiffReviewPane,
│   │   │                            # TerminalPane (xterm.js)
│   │   └── settings/                # SettingsDialog, ProvidersTab, ModelsTab, SkillsTab,
│   │                                # McpTab, AppearanceTab, PermissionsTab, ShortcutsTab, SystemTab
│   └── types/                       # 与 Rust API 对齐的 TS 类型定义
├── Cargo.toml                       # Cargo Workspace 根配置
├── crates/
│   ├── gda-core/                    # 共享领域模型、错误类型、事件枚举、配置结构
│   ├── gda-storage/                 # SQLite (sqlx + migrations) + RuntimeStore (Redis + Memory) + Keyring/DPAPI
│   ├── gda-llm/                     # LlmProvider Trait + async-openai (Chat & Responses) + 模型能力探测
│   ├── gda-tools/                   # 内置工具集 (FS/Glob/Grep/Edit/Git/ConPTY) + 权限校验与审批闸门
│   ├── gda-mcp/                     # rmcp 客户端池 (stdio + Streamable HTTP/SSE) + 预设游戏引擎模板
│   ├── gda-skills/                  # SKILL.md 解析/扫描/热重载 + Claude/Cursor/Codex 导入器
│   ├── gda-agent/                   # Agent Loop 状态机、工具调度、上下文压缩、分支回溯
│   └── gda-server/                  # poem HTTP + SSE + WS 路由、中间件、静态/开发独立启动入口
└── src-tauri/                       # Tauri 2 桌面宿主
    ├── Cargo.toml
    ├── tauri.conf.json
    ├── capabilities/default.json
    └── src/
        ├── main.rs
        ├── lib.rs                   # 拉起 gda-server(poem)、系统托盘、窗口控制、IPC 注册
        └── commands.rs
```

---

## 4. 锁定技术栈与关键依赖清单

### 4.1 后端（Rust Edition 2021 / 2024）

| 模块 | 推荐 Crate | 用途与选型说明 |
| :--- | :--- | :--- |
| **桌面框架** | `tauri = "2"`, `tauri-plugin-dialog`, `tauri-plugin-shell`, `tauri-plugin-opener`, `tauri-plugin-window-state` | Windows 原生窗口、托盘、文件对话框、窗口位置记忆 |
| **Web 服务** | `poem = "3"` (features: `sse`, `websocket`, `cors`, `tower-compat`) | 按需求使用 `poem` 构建内嵌本地 HTTP / SSE / WebSocket 服务 |
| **OpenAI SDK** | `async-openai`（启用 `byot` / 完整 Chat + Responses 特性） | Rust 社区主流 OpenAI SDK，支持自定义 `OpenAIConfig`（Base URL、Headers、API Key）、流式 Tool Calls |
| **SQLite** | `sqlx = "0.8"` (`runtime-tokio`, `sqlite`, `migrate`, `chrono`, `uuid`) | 编译期/运行时健壮的异步 SQLite 驱动，WAL 模式支持并发读写与自动迁移 |
| **Redis** | `redis = "0.27"` (`tokio-comp`, `connection-manager`, `streams`) | 异步连接池、Pub/Sub、Streams 断线重放、分布式/并发锁与热缓存 |
| **MCP 协议** | `rmcp`（Rust 官方 MCP SDK，支持 `client`, `transport-child-process`, `transport-streamable-http-client`） | 标准 MCP 客户端实现，统一支持 `stdio` 与 `Streamable HTTP / SSE` |
| **终端 PTY** | `portable-pty` | Windows 原生 ConPTY 支持，驱动 WorkPanel 集成终端与交互式命令执行 |
| **凭据安全** | `keyring`（Windows Credential Manager）或 `windows` crate DPAPI | BYOK API Key 加密存储，禁止明文落盘至 SQLite |
| **文件与搜索** | `ignore`（ripgrep 同源）, `globset`, `similar`（diff 生成）, `notify`（文件监听）, `git2` 或 `git` CLI 包装 | 高性能忽略游戏引擎超大目录（`Library/`、`Intermediate/`、`Binaries/`），精准生成 Unified Diff |
| **文本/Token** | `tiktoken-rs`, `serde`, `serde_json`, `serde_yaml`, `uuid` (v7), `chrono`, `tracing`, `tracing-subscriber`, `dashmap`, `tokio-util` (`CancellationToken`) | Token 估算、YAML frontmatter 解析、有序主键 UUIDv7、结构化日志与运行取消 |

### 4.2 前端（Vite + TypeScript + Vue 3）

| 能力 | 推荐包 | 说明 |
| :--- | :--- | :--- |
| **核心框架** | `vue` (3.5+), `vite` (6+), `typescript` (5.7+), `pinia`, `@vueuse/core` | 响应式状态与组合式工具 |
| **样式与原语** | `tailwindcss` (v4), `reka-ui`, `lucide-vue-next` | 无样式高可访问性弹窗/下拉/Tabs/Tooltip，像素级复刻 PI-Desktop 视觉 |
| **富文本渲染** | `markdown-it` (或 `marked`), `shiki`, `mermaid`, `katex`, `dompurify` | 与 PI-Desktop 一致的代码高亮、流程图、公式渲染及 XSS 净化 |
| **代码/Diff 预览** | `codemirror` + `@codemirror/merge`（或 `@pierre/diffs` / `diff2html`） | 轻量且启动快的右栏文件预览与行内/分栏 Diff 审查 |
| **集成终端** | `@xterm/xterm`, `@xterm/addon-fit`, `@xterm/addon-web-links` | 对接 `poem` WebSocket + Rust `portable-pty` ConPTY |
| **虚拟列表** | `@tanstack/vue-virtual` | 保障超长 Agent 会话（数百轮工具调用）零卡顿滚动 |
| **Tauri 绑定** | `@tauri-apps/api`, `@tauri-apps/plugin-dialog`, `@tauri-apps/plugin-opener` | 原生桌面交互 |

---

## 5. 存储层设计：SQLite Schema 与 Redis Keyspace

### 5.1 职责划分
- **SQLite（持久化真源）**：存储所有需跨重启保留的数据；开启 `PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000;`。DB 路径：`%APPDATA%\GameDevAgent\data.db`。
- **Redis（热态运行时层）**：通过 `RuntimeStore` Trait 封装：
  - Redis 可用时：使用真实 Redis（默认 `redis://127.0.0.1:6379/0`，可在设置页修改并热重连）。
  - Redis 不可用时：自动降级为 `InMemoryRuntimeStore`（`DashMap` + `tokio::sync::broadcast` + 内存 RingBuffer），UI 状态栏显示 `Redis: Fallback (Memory)` 并在系统设置页提供连接检测与重连按钮。

### 5.2 SQLite 核心表结构（DDL 蓝图）

```sql
-- 1. 项目（对应游戏工程根目录）
CREATE TABLE projects (
    id              TEXT PRIMARY KEY,          -- UUIDv7
    name            TEXT NOT NULL,
    root_path       TEXT NOT NULL UNIQUE,      -- 规范化后的 Windows 绝对路径
    engine_hint     TEXT NOT NULL DEFAULT 'generic', -- generic | unity | unreal | godot | web
    default_model_id TEXT,
    ignore_patterns TEXT NOT NULL DEFAULT '[]', -- JSON 数组（项目自定义忽略规则）
    archived        INTEGER NOT NULL DEFAULT 0,
    created_at      INTEGER NOT NULL,
    updated_at      INTEGER NOT NULL
);

-- 2. 会话（支持归属项目或临时会话，支持会话树/分支）
CREATE TABLE sessions (
    id                  TEXT PRIMARY KEY,
    project_id          TEXT REFERENCES projects(id) ON DELETE SET NULL, -- NULL 表示临时会话
    parent_session_id   TEXT REFERENCES sessions(id) ON DELETE SET NULL, -- 分支来源会话
    forked_from_msg_id  TEXT,                                            -- 从哪条消息分叉
    title               TEXT NOT NULL,
    permission_mode     TEXT NOT NULL DEFAULT 'ask', -- ask | accept_edits | auto
    provider_id         TEXT,
    model_id            TEXT,
    status              TEXT NOT NULL DEFAULT 'idle', -- idle | running | awaiting_approval | error
    archived            INTEGER NOT NULL DEFAULT 0,
    pinned              INTEGER NOT NULL DEFAULT 0,
    context_tokens_used INTEGER NOT NULL DEFAULT 0,
    context_tokens_max  INTEGER NOT NULL DEFAULT 128000,
    created_at          INTEGER NOT NULL,
    updated_at          INTEGER NOT NULL
);

-- 3. 消息（含角色、思考内容、正文、附件、上下文压缩摘要标记）
CREATE TABLE messages (
    id              TEXT PRIMARY KEY,
    session_id      TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    parent_msg_id   TEXT REFERENCES messages(id) ON DELETE SET NULL,
    role            TEXT NOT NULL,             -- system | user | assistant | tool | summary
    content_json    TEXT NOT NULL,             -- 结构化块数组: text / thinking / image / file_ref / tool_use / tool_result
    reasoning_text  TEXT,                      -- 独立保存思考链（兼容 DeepSeek / o-series / Responses）
    usage_json      TEXT,                      -- { prompt_tokens, completion_tokens, cached_tokens }
    is_compacted    INTEGER NOT NULL DEFAULT 0,-- 已被压缩归档的历史消息
    created_at      INTEGER NOT NULL
);

-- 4. 工具执行记录（便于折叠渲染、Diff 审查、审批审计）
CREATE TABLE tool_executions (
    id              TEXT PRIMARY KEY,
    session_id      TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    message_id      TEXT NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
    tool_call_id    TEXT NOT NULL,             -- LLM 返回的 call_id
    source          TEXT NOT NULL,             -- builtin | mcp
    server_name     TEXT,                      -- MCP server 名（builtin 为 NULL）
    tool_name       TEXT NOT NULL,
    arguments_json  TEXT NOT NULL,
    status          TEXT NOT NULL,             -- pending_approval | approved | rejected | running | succeeded | failed
    result_text     TEXT,
    diff_patch      TEXT,                      -- 文件变更类工具的 unified diff
    started_at      INTEGER,
    finished_at     INTEGER
);

-- 5. BYOK Provider 配置（API Key 仅存凭据引用 ID，真值在 Windows Credential Manager）
CREATE TABLE providers (
    id              TEXT PRIMARY KEY,
    name            TEXT NOT NULL,
    kind            TEXT NOT NULL,             -- openai_compatible | openai_responses | anthropic_reserved | gemini_reserved
    base_url        TEXT NOT NULL,
    api_key_ref     TEXT,                      -- keyring entry key（可空，如 Ollama）
    extra_headers   TEXT NOT NULL DEFAULT '{}',-- JSON map
    enabled         INTEGER NOT NULL DEFAULT 1,
    is_builtin      INTEGER NOT NULL DEFAULT 0,
    created_at      INTEGER NOT NULL,
    updated_at      INTEGER NOT NULL
);

-- 6. 模型目录（支持手动添加与 /v1/models 拉取）
CREATE TABLE models (
    id                  TEXT PRIMARY KEY,      -- <provider_id>:<model_slug>
    provider_id         TEXT NOT NULL REFERENCES providers(id) ON DELETE CASCADE,
    model_slug          TEXT NOT NULL,         -- e.g. gpt-4.1 / deepseek-reasoner / qwen2.5-coder
    display_name        TEXT NOT NULL,
    api_mode            TEXT NOT NULL DEFAULT 'chat_completions', -- chat_completions | responses
    context_window      INTEGER NOT NULL DEFAULT 128000,
    max_output_tokens   INTEGER NOT NULL DEFAULT 8192,
    supports_vision     INTEGER NOT NULL DEFAULT 0,
    supports_tools      INTEGER NOT NULL DEFAULT 1,
    supports_reasoning  INTEGER NOT NULL DEFAULT 0,
    enabled             INTEGER NOT NULL DEFAULT 1
);

-- 7. MCP Server 注册表（全局与项目双作用域）
CREATE TABLE mcp_servers (
    id              TEXT PRIMARY KEY,
    scope           TEXT NOT NULL,             -- global | project
    project_id      TEXT REFERENCES projects(id) ON DELETE CASCADE,
    name            TEXT NOT NULL,             -- 唯一标识（用于工具前缀 mcp__<name>__<tool>）
    transport       TEXT NOT NULL,             -- stdio | streamable_http | sse
    config_json     TEXT NOT NULL,             -- stdio:{command,args,env,cwd} | http:{url,headers_ref}
    preset_tag      TEXT,                      -- unity | blender | unreal | custom
    enabled         INTEGER NOT NULL DEFAULT 1,
    auto_approve    TEXT NOT NULL DEFAULT '[]',-- 免审批工具白名单 JSON 数组
    created_at      INTEGER NOT NULL,
    updated_at      INTEGER NOT NULL
);

-- 8. Skill 启停与作用域覆盖（真源为磁盘 SKILL.md，此表仅记录启停/固定状态）
CREATE TABLE skill_states (
    skill_key       TEXT PRIMARY KEY,          -- global:<name> | project:<project_id>:<name>
    scope           TEXT NOT NULL,
    project_id      TEXT REFERENCES projects(id) ON DELETE CASCADE,
    enabled         INTEGER NOT NULL DEFAULT 1,
    pinned          INTEGER NOT NULL DEFAULT 0,
    updated_at      INTEGER NOT NULL
);

-- 9. 全局应用设置（外观、对话显示、Shell、Redis 连接串、快捷键）
CREATE TABLE app_settings (
    key             TEXT PRIMARY KEY,
    value_json      TEXT NOT NULL,
    updated_at      INTEGER NOT NULL
);

CREATE INDEX idx_sessions_project_updated ON sessions(project_id, archived, updated_at DESC);
CREATE INDEX idx_messages_session_created ON messages(session_id, created_at ASC);
CREATE INDEX idx_tools_session_msg ON tool_executions(session_id, message_id);
```

### 5.3 Redis Keyspace 与 `RuntimeStore` 抽象设计

所有 Key 统一使用前缀 `gda:`：

| Redis Key | 数据结构 | TTL | 用途 |
| :--- | :--- | :--- | :--- |
| `gda:run:{run_id}:stream` | **Redis Stream** (`XADD` / `XRANGE` / `XREAD`) | 24h | 存储单次 Agent Run 的结构化增量事件，支持前端刷新页面/切换会话后通过 `Last-Event-ID` 无缝断线续传 |
| `gda:session:{session_id}:lock` | **String** (`SET NX EX`) | 60s（心跳续期） | 保证同一会话不会并发启动两个写冲突的 Agent Run |
| `gda:run:{run_id}:cancel` | **Pub/Sub Channel + Key** | 1h | 前端点击 Stop 时发布取消信号，驱动 Rust `CancellationToken` 秒级中断 LLM 流与子进程 |
| `gda:approval:{approval_id}` | **Pub/Sub Channel + Hash** | 30m | 挂起工具审批状态；用户点击允许/拒绝后即时唤醒阻塞中的 Agent Loop |
| `gda:mcp:{server_id}:tools` | **String (JSON)** | 10m | 缓存 MCP Server 发现的 Tool Schema，加速会话启动与 Composer 展示 |
| `gda:models:{provider_id}` | **String (JSON)** | 15m | 缓存 BYOK Provider 的 `/v1/models` 探测结果 |

`gda-storage` 对外暴露统一异步 Trait：
```rust
#[async_trait]
pub trait RuntimeStore: Send + Sync {
    async fn health(&self) -> RuntimeHealth; // RedisConnected { latency_ms } | MemoryFallback { reason }
    async fn append_run_event(&self, run_id: &str, event: &AgentStreamEvent) -> Result<String>;
    async fn read_run_events_since(&self, run_id: &str, last_id: Option<&str>) -> Result<Vec<(String, AgentStreamEvent)>>;
    async fn subscribe_run_events(&self, run_id: &str) -> Result<BoxStream<'static, (String, AgentStreamEvent)>>;
    async fn acquire_session_lock(&self, session_id: &str, run_id: &str) -> Result<bool>;
    async fn release_session_lock(&self, session_id: &str, run_id: &str) -> Result<()>;
    async fn signal_cancel(&self, run_id: &str) -> Result<()>;
    async fn cache_get(&self, key: &str) -> Result<Option<String>>;
    async fn cache_set(&self, key: &str, value: &str, ttl_secs: u64) -> Result<()>;
}
```

---

## 6. 通信契约：Tauri IPC 与 `poem` API

### 6.1 Tauri IPC（仅原生桌面职责）
- `get_backend_bootstrap() -> { base_url, token, app_version, data_dir }`
- `pick_directory() -> Option<String>` / `pick_files(filters) -> Vec<String>`
- `open_in_explorer(path)` / `open_external_url(url)`
- `window_minimize()` / `window_toggle_maximize()` / `window_close()`（支持关闭到托盘偏好）
- `keyring_set_secret(ref_id, secret)` / `keyring_delete_secret(ref_id)`（或由 Rust 后端内部直接调用 `gda-storage::SecretStore`，前端提交明文 Key 走本地 TLS/Token POST 后立即加密落入 Windows Credential Manager，绝不回传明文，仅返回脱敏掩码 `sk-****1234`）

### 6.2 `poem` REST + SSE + WebSocket API（前缀 `/api/v1`）

| 分组 | 方法与路径 | 说明 |
| :--- | :--- | :--- |
| **系统与健康** | `GET /health` | 返回服务状态、SQLite 状态、Redis 连接/降级状态 |
| | `GET/PATCH /settings` | 读写全局设置（外观/对话显示/Shell/Redis/快捷键） |
| | `POST /system/redis/test` | 测试并热切换 Redis 连接串 |
| **项目管理** | `GET/POST /projects`, `PATCH/DELETE /projects/:id` | 增删改查/归档游戏工程目录，自动探测引擎类型（检查 `ProjectSettings/ProjectVersion.txt`→Unity、`*.uproject`→Unreal、`project.godot`→Godot） |
| **会话与分支** | `GET/POST /sessions`, `GET/PATCH/DELETE /sessions/:id` | 会话 CRUD、移动项目、归档、批量删除、全文搜索 |
| | `POST /sessions/:id/branch` | 从指定 `message_id` 创建会话分支（复制上下文指针与历史消息） |
| | `POST /sessions/:id/compact` | 手动触发上下文摘要压缩 |
| **Agent 运行与流** | `POST /sessions/:id/runs` | 提交用户输入（文本 + 附件 + 激活 Skill + 当前模型/权限模式），返回 `{ run_id }` |
| | `GET /runs/:run_id/events` (**SSE**) | 订阅流式事件，支持 `Last-Event-ID` 从 Redis/内存重放 |
| | `POST /runs/:run_id/cancel` | 中断当前 Run（停止 LLM 流并终止运行中的子进程） |
| | `POST /approvals/:approval_id` | 提交工具审批结果：`{ decision: "allow_once" | "allow_session" | "reject", reason? }` |
| **BYOK Provider** | `GET/POST /providers`, `PATCH/DELETE /providers/:id` | Provider CRUD（写入 API Key 自动转存 Windows Keyring） |
| | `POST /providers/:id/test` / `POST /providers/:id/sync-models` | 连通性测试与拉取可用模型列表 |
| | `GET/POST/PATCH/DELETE /models` | 模型启用状态与能力参数管理 |
| **Skills 管理** | `GET /skills?project_id=...` | 扫描并返回全局 + 项目 `SKILL.md` 清单及启停状态 |
| | `POST /skills/reload` | 重新扫描磁盘 Skills |
| | `PATCH /skills/:skill_key` | 启用/禁用/置顶 Skill |
| | `POST /skills/import` | 从本地路径或 Claude / Cursor / Codex 目录一键导入 Skill |
| **MCP 管理** | `GET/POST /mcp/servers`, `PATCH/DELETE /mcp/servers/:id` | 全局/项目 MCP CRUD（含 Unity/Blender/Unreal 预设模板） |
| | `POST /mcp/servers/:id/reconnect` / `GET /mcp/servers/:id/tools` | 重连 MCP Server 并列出实时工具与健康状态 |
| | `POST /mcp/import` | 从 Claude / Cursor / Codex JSON 配置一键导入 MCP |
| **WorkPanel** | `GET /projects/:id/files?path=...` | 工作区目录树（自动套用游戏引擎默认忽略规则） |
| | `GET /projects/:id/file-content?path=...` | 读取文本文件内容（大文件/二进制文件返回安全元信息提示） |
| | `GET /projects/:id/git/diff` | 获取工作区 Git 变更列表与 Unified Diff（供 Review Tab 审查） |
| | `GET /ws/terminal?project_id=...` (**WebSocket**) | 双向流式连接 Rust `portable-pty` PowerShell/cmd 终端（含 `resize` 控制帧） |

### 6.3 SSE 流式事件契约（`AgentStreamEvent`）
```ts
export type AgentStreamEvent =
  | { type: 'run_started'; runId: string; sessionId: string; assistantMsgId: string }
  | { type: 'thinking_delta'; delta: string }
  | { type: 'text_delta'; delta: string }
  | { type: 'tool_call_detected'; toolExecId: string; callId: string; source: 'builtin' | 'mcp'; serverName?: string; toolName: string; argsPreview: string }
  | { type: 'approval_required'; approvalId: string; toolExecId: string; toolName: string; riskLevel: 'low' | 'medium' | 'high'; summary: string; args: unknown; diffPreview?: string }
  | { type: 'tool_call_started'; toolExecId: string }
  | { type: 'tool_call_output_delta'; toolExecId: string; stream: 'stdout' | 'stderr'; delta: string }
  | { type: 'tool_call_finished'; toolExecId: string; status: 'succeeded' | 'failed' | 'rejected'; resultPreview: string; diffPatch?: string; durationMs: number }
  | { type: 'context_usage'; usedTokens: number; maxTokens: number; compacted?: boolean }
  | { type: 'run_finished'; finishReason: 'stop' | 'cancelled' | 'max_steps' | 'error'; error?: string };
```

---

## 7. Agent Loop 状态机与工具/权限/上下文设计

### 7.1 Agent Loop 状态机（`gda-agent`）

```mermaid
stateDiagram-v2
    [*] --> AcquireLock
    AcquireLock --> AssembleContext : 锁定会话成功
    AssembleContext --> CheckCompaction : 注入 System Prompt + Active Skills + Workspace Info + Tools
    CheckCompaction --> CompactHistory : Token 超过阈值 (默认 85%)
    CompactHistory --> CallLLM : 生成摘要并标记旧消息 compacted
    CheckCompaction --> CallLLM : Token 正常
    CallLLM --> StreamResponse : async-openai 流式请求
    StreamResponse --> ParseOutput : 流结束或被 Cancel
    ParseOutput --> Finalize : 无 tool_calls (纯文本完成)
    ParseOutput --> PermissionGate : 包含 1..N 个 tool_calls
    PermissionGate --> AwaitApproval : 需人工确认 (Ask / 高危操作)
    AwaitApproval --> ExecuteTools : 用户 Allow
    AwaitApproval --> RecordRejection : 用户 Reject
    PermissionGate --> ExecuteTools : 自动放行 (Auto / 只读 / AcceptEdits白名单)
    ExecuteTools --> PersistToolResults : 内置工具或 rmcp 工具执行 (支持并行只读)
    RecordRejection --> PersistToolResults
    PersistToolResults --> CallLLM : step < max_steps (默认 30)
    PersistToolResults --> Finalize : 达到 max_steps
    StreamResponse --> Finalize : Cancelled / Fatal Error
    Finalize --> [*] : 释放会话锁并落盘
```

### 7.2 `async-openai` BYOK 兼容性关键设计（`gda-llm`）
1. **双模式支持**：
   - `chat_completions`（默认）：基于 `async-openai` Chat Completions Streaming，兼容 99% BYOK 端点（OpenAI / DeepSeek / OpenRouter / SiliconFlow / Ollama / vLLM / Gemini OpenAI 兼容层）。
   - `responses`：基于 `async-openai` Responses API，支持 OpenAI 官方推理模型与原生 `reasoning` 摘要块。
2. **DeepSeek / 推理模型兼容**：在反序列化流式 Chunk 时额外兼容非标准扩展字段 `delta.reasoning_content`（许多 OpenAI 兼容推理模型使用该字段），统一映射为 `AgentStreamEvent::ThinkingDelta`。
3. **指数退避重试**：针对 `429 / 502 / 503 / 网络抖动` 实现可配置重试策略（对齐 PI-Desktop 的 provider retry 设置），流中断后支持提示重试而不丢失已产生历史。

### 7.3 内置工具集与游戏开发防呆设计（`gda-tools`）
v1 内置 8 个核心工具，全部强制校验**工作区路径规范化（`dunce::canonicalize` 防止 `..` 越权）**：

| 工具名 | 风险级别 | 说明与游戏开发专项优化 |
| :--- | :--- | :--- |
| `read_file` | ReadOnly | 按行区间读取（带行号、单次字节/行数上限）；自动拦截超大二进制资产（`.fbx/.uasset/.png/.wav/.dll/.pdb`）并返回文件元信息 |
| `list_dir` / `glob_files` | ReadOnly | 基于 `ignore` crate；**默认内置游戏引擎忽略表**：Unity (`Library/`, `Temp/`, `Obj/`, `Logs/`, `Build/`), Unreal (`Intermediate/`, `Saved/`, `Binaries/`, `DerivedDataCache/`), Godot (`.godot/`), 通用 (`.git/`, `node_modules/`, `target/`) |
| `grep_search` | ReadOnly | 正则/字面量高速全文检索，自动跳过二进制与忽略目录 |
| `write_file` | Edit | 创建或覆写文件，执行前计算 Unified Diff 供审批卡片与 Review 面板展示 |
| `edit_file` | Edit | 精确锚点替换（支持单次/多处 Edits，匹配失败原子回滚不写半截文件），返回 Unified Diff |
| `run_command` | Shell | 通过 Windows PowerShell (`pwsh` 优先，回退 `powershell.exe`) + ConPTY 执行命令，强制 UTF-8 输出、实时推送 `stdout/stderr`、支持超时与 `CancellationToken` 杀死整个进程树（Windows Job Object） |
| `git_status_diff` | ReadOnly | 查看项目 Git 状态与改动 Diff，辅助 Agent 在提交前自检 |
| `read_skill` | ReadOnly | 当会话中按需触发某个 Skill 时加载完整 `SKILL.md` 与其同目录辅助文档 |

### 7.4 三级权限模式（对齐 PI-Desktop）
1. **`ask`（默认安全模式）**：`ReadOnly` 自动执行；`Edit`、`Shell`、非只读 `MCP` 工具均弹窗/内联卡片审批。
2. **`accept_edits`（高效开发模式）**：工作区内 `ReadOnly` 与 `Edit` 自动执行；`Shell`、`工作区外路径`、破坏性 `MCP` 工具需审批。
3. **`auto`（全自动模式）**：除高危黑名单命令（如 `rm -rf /`、格式化磁盘、工作区外删除）外全部自动执行；仍可在每次审批中点“本会话允许该工具”。

---

## 8. Skill 与 MCP 管理系统设计

### 8.1 Skill 系统（`gda-skills`）
- **目录规范与优先级**：
  1. 项目级：`<project_root>/.agents/skills/<skill-name>/SKILL.md`（最高优先级，同名覆盖全局）
  2. 全局级：`%USERPROFILE%\.agents\skills\<skill-name>\SKILL.md`
  3. 应用内置预置：`resources/builtin-skills/`（如游戏开发通用排查、MCP 调试引导）
- **Frontmatter 解析**：解析 YAML `name`、`description`、`tags`（允许容错非标准字段），在 System Prompt 中仅注入启用 Skill 的紧凑索引（Progressive Disclosure），避免爆上下文；用户在 Composer 输入 `/skill-name` 可显式激活并注入该 Skill。
- **一键导入器**：支持扫描本机常见工具目录（`~/.claude/skills`、`~/.cursor/skills`、`~/.codex/skills`、`~/.gemini/antigravity/skills`）预览并复制到 `~/.agents/skills` 或当前项目 `.agents/skills`。

### 8.2 MCP 管理系统（`gda-mcp`）
- **协议实现**：基于 `rmcp` 管理多 Server 生命周期（启动/健康检查/重连/优雅关闭），支持：
  - `stdio`：启动本地命令行 MCP Server（自动处理 Windows `.cmd`/`.exe`/`npx`/`uvx` 参数与环境变量注入）
  - `streamable_http` / `sse`：连接本地或远程 HTTP MCP（如 UnityMCP 的本地 HTTP Bridge）
- **工具命名空间**：将 MCP 工具统一注册为 `mcp__<server_name>__<tool_name>`（自动做 OpenAI function name 合法字符清洗 `[a-zA-Z0-9_-]{1,64}` 与映射表还原）。
- **游戏引擎 MCP 预置模板（UI 一键添加）**：
  - **Unity MCP 模板**：预填标准 Unity MCP HTTP/stdio 连接表单与端口提示，一键测试连接并列出工具。
  - **Blender MCP 模板**：预填 `uvx` / Python `stdio` 模板，自动绑定本地 Blender Socket 端口。
  - **Unreal MCP 模板**：预填本地 stdio / HTTP 桥接配置表单。
  - **一键导入**：支持读取 Claude Desktop / Cursor / Antigravity 的 `mcpServers` JSON 片段批量导入。

---

## 9. 前端设计规范：对齐 PI-Desktop v0.24.0 的 Vue 3 工作台

### 9.1 三栏桌面布局与窗口规范
- **Windows 无边框自定义标题栏**：隐藏系统原生边框，右上角渲染 Win32 最小化/最大化/关闭按钮（预留 `--ds-window-controls-width: 138px`，顶部 `--ds-toolbar-height: 40px`），空白区域配置 `data-tauri-drag-region`。
- **三栏可拖拽工作台**：
  1. **左栏（Sidebar，默认 260px，可折叠）**：
     - 顶部快捷操作：New Chat、搜索会话、打开设置。
     - 项目分组树（支持拖拽文件夹添加项目、显示引擎图标徽标 Unity/Unreal/Godot/Generic、归档与展开折叠）。
     - 会话列表：显示运行中呼吸灯/审批待处理徽标、分支缩进树图标、右键菜单（重命名/创建分支/移动项目/复制 ID/归档/删除）、批量选择删除模式。
     - 底部状态条：Redis 状态点（绿=Redis / 黄=Memory Fallback）、MCP 活跃计数、设置入口。
  2. **中栏（ChatSurface，自适应主区域）**：
     - 顶部会话头：标题编辑、当前项目面包屑、会话分支切换、打开/收起右侧 WorkPanel 按钮、会话内搜索触发（`Ctrl+F`）。
     - 消息滚动区（`@tanstack/vue-virtual`）：
       - 空态欢迎页（EmptyHero + 快捷项目/引擎提示词卡片）。
       - Markdown 正文（Shiki 亮/暗双主题代码块一键复制、Mermaid 图表渲染、KaTeX 公式）。
       - **可折叠 Thinking 区块**（默认跟随后端/外观设置 `autoCollapseThinking`）。
       - **可折叠 Tool Call 分组卡片**（连续多步工具调用自动聚合，支持展开查看入参/实时 stdout/Unified Diff，支持 `autoCollapseSettledGroups`）。
       - **内联审批卡片（ApprovalCard）**：展示风险等级、目标路径或命令、Diff 预览与 `允许一次 / 本会话允许 / 拒绝` 按钮。
     - 底部悬浮 **Composer**：
       - 附件预览条（图片/文件引用/代码片段）。
       - 多行自适应输入框（支持 `/` 触发 Skill 与命令菜单、`@` 触发工作区文件引用、`Enter` 发送 / `Shift+Enter` 换行，可在设置切换）。
       - 底部工具栏：ModelPicker（按 Provider 分组 + 搜索）、PermissionPicker（`Ask` / `Accept Edits` / `Auto`）、附件按钮、上下文用量胶囊（点击可手动 Compact）、发送/停止按钮。
  3. **右栏（WorkPanel，默认收起或 420px 可拖拽分屏）**：
     - **Files Tab**：工作区文件树（尊重忽略规则）+ 只读/快速预览（CodeMirror 6，支持语法高亮与外部打开）。
     - **Review Tab**：实时聚合当前项目 Git Diff 与本次会话产生的文件 Diff，支持 Unified / Split 切换与快速跳转对应工具调用。
     - **Terminal Tab**：基于 `xterm.js` + `poem` WebSocket + Rust ConPTY 的真正 Windows PowerShell 集成终端，支持多标签页与自动切至当前项目目录。

### 9.2 设置中心信息架构（SettingsDialog）
全屏/大模态双栏设置弹窗（左侧导航轨 `--ds-settings-rail-bg`，右侧内容区）：
1. **Appearance（外观）**：主题模式（Light / Dark / System）、字号缩放（`--font-scale` 90%–120%）、紧凑/舒适密度、对话显示开关（自动折叠思考链、自动折叠已完成工具组、上下文显示方式：已用/剩余）。
2. **Providers & Models（BYOK）**：内置模板（OpenAI / DeepSeek / OpenRouter / Ollama / Custom OpenAI-Compatible）增删改、API Key 安全录入与测试连接、一键拉取模型列表与能力标签编辑。
3. **Skills**：Global / Project 作用域切换、搜索过滤、启停开关、查看 `SKILL.md` 内容、重新扫描、从 Claude/Cursor/Codex 一键导入。
4. **MCP Servers**：Global / Project 作用域切换、内置游戏引擎预设模板（Unity / Blender / Unreal）、手动添加（stdio / HTTP）、实时连接状态与工具列表查看、重连、一键导入。
5. **Agent & Permissions**：默认权限模式、最大步数、默认 Shell（PowerShell 7 / Windows PowerShell）、自动压缩阈值、重试策略。
6. **Shortcuts（快捷键）**：常用快捷键一览（新建会话、切换侧栏、切换 WorkPanel、会话搜索、停止生成、打开设置）。
7. **System & About**：Redis 连接串配置与实时测试/状态、SQLite 数据目录打开与备份、日志目录与版本信息。

### 9.3 视觉 Design Tokens（直接提取并对齐本地 PI-Desktop v0.24.0）

前端 `src/styles/tokens.css` 必须以以下语义 Token 为基线构建，严禁硬编码散落色值：

```css
:root {
  --font-sans: -apple-system, BlinkMacSystemFont, "Segoe UI", system-ui, sans-serif;
  --font-mono: ui-monospace, "SFMono-Regular", Menlo, Consolas, "Cascadia Mono", monospace;
  --font-scale: 1;
  --text-xs: calc(11px * var(--font-scale));
  --text-sm: calc(12px * var(--font-scale));
  --text-base: calc(14px * var(--font-scale));
  --text-lg: calc(16px * var(--font-scale));
  --text-xl: calc(20px * var(--font-scale));

  --radius-3xs: 4px;
  --radius-2xs: 6px;
  --radius-xs: 8px;
  --radius-sm: 10px;
  --radius-md: 12px;
  --radius-lg: 16px;
  --radius-xl: 20px;
  --radius-full: 9999px;

  --ds-toolbar-height: 40px;
  --ds-window-controls-width: 138px;
  --motion-ease-standard: cubic-bezier(0.4, 0, 0.2, 1);
}

:root[data-theme="dark"] {
  color-scheme: dark;
  --ds-bg-under: #000000;
  --ds-bg-sidebar: #0d0d0d;
  --ds-bg-primary: #181818;
  --ds-bg-secondary: #212121;
  --ds-bg-tertiary: #282828;
  --ds-bg-composer: #212121;
  --ds-bg-elevated: color-mix(in oklab, #212121 96%, transparent);
  --ds-bg-hover: color-mix(in oklab, #ffffff 6%, transparent);
  --ds-bg-active: color-mix(in oklab, #ffffff 10%, transparent);
  --ds-text-primary: #ffffff;
  --ds-text-secondary: color-mix(in oklab, #ffffff 70%, transparent);
  --ds-text-muted: color-mix(in oklab, #ffffff 45%, transparent);
  --ds-border-default: color-mix(in oklab, #ffffff 8%, transparent);
  --ds-border-strong: color-mix(in oklab, #ffffff 14%, transparent);
  --ds-accent: #ffffff;
  --ds-error: #ff6764;
  --ds-warning: #ff8549;
  --ds-purple: #c27aff;
  --ds-success: #34d399;
}

:root[data-theme="light"] {
  color-scheme: light;
  --ds-bg-under: #f9f9f9;
  --ds-bg-sidebar: #f3f3f3;
  --ds-bg-primary: #ffffff;
  --ds-bg-secondary: #f9f9f9;
  --ds-bg-tertiary: #f3f3f3;
  --ds-bg-composer: #ffffff;
  --ds-bg-elevated: #ffffff;
  --ds-bg-hover: color-mix(in oklab, #181818 5%, transparent);
  --ds-bg-active: color-mix(in oklab, #181818 8%, transparent);
  --ds-text-primary: #181818;
  --ds-text-secondary: color-mix(in oklab, #181818 68%, transparent);
  --ds-text-muted: color-mix(in oklab, #181818 45%, transparent);
  --ds-border-default: color-mix(in oklab, #181818 9%, transparent);
  --ds-border-strong: color-mix(in oklab, #181818 16%, transparent);
  --ds-accent: #181818;
  --ds-error: #e02e2a;
  --ds-warning: #e25507;
  --ds-purple: #7c3aed;
  --ds-success: #059669;
}
```

---

## 10. 分阶段实施里程碑与验收标准（M0–M6）

后续开发者 / Agent 应**严格按里程碑顺序推进**，每阶段完成对应验证门禁后再进入下一阶段：

| 里程碑 | 核心交付内容 | 验收标准（Definition of Done） |
| :--- | :--- | :--- |
| **M0：工程骨架与宿主拉通** | 初始化 Cargo Workspace、Tauri 2 + Vite + Vue 3 + Tailwind v4 + Reka UI；内嵌 `poem` 随机端口启动与 Token 鉴权；Windows 无边框标题栏与主题 Token 骨架 | `cargo check`、`pnpm build`、`tauri dev` 启动成功；前端拿到 Bootstrap Token 并成功请求 `GET /api/v1/health` |
| **M1：存储与 BYOK 底座** | `gda-storage` SQLite 全量迁移 + Windows Keyring 加密存储 + `RuntimeStore`（Redis + 内存自动降级）；`gda-llm` `async-openai` 客户端；Settings 中的 Providers/Models/System(Redis)/Appearance 页面 | 可新增 DeepSeek/OpenAI/Ollama 等 BYOK Provider，Key 不明文入库，测试连通与拉取模型成功；断开与开启 Redis 均可正常启动且状态准确切换 |
| **M2：Agent Loop 与核心对话流** | `gda-agent` 状态机（Chat Completions + Responses 流式解析、思考链提取、取消中断、上下文估算与压缩）；`poem` SSE 与 Redis Stream 断线重放；左栏项目/会话/分支/归档 + 中栏 ChatSurface（Markdown/Shiki/Mermaid/KaTeX/折叠/搜索）+ Composer | 端到端流式多轮对话正常；刷新/切会话不丢流；支持从任意消息 Fork 分支；点击 Stop 1 秒内中断生成 |
| **M3：内置工具、权限审批与 WorkPanel** | `gda-tools` 8 个核心工具（含游戏引擎默认忽略规则、Windows Job Object 进程树清理）；3 级权限模式与内联 ApprovalCard；右栏 WorkPanel（文件树+CodeMirror 预览、Git/Session Diff Review、ConPTY + xterm.js 终端） | Agent 可安全读写游戏工程文件、跑 PowerShell 构建命令并在 `Ask` 模式下被审批卡片拦截；右栏可实时查看文件、Diff 并在内置终端交互输入命令 |
| **M4：Skill 管理系统** | `gda-skills` 扫描 `~/.agents/skills` 与 `<project>/.agents/skills`；Frontmatter 解析与按需注入；Composer `/` 菜单；Settings Skills 页与 Claude/Cursor/Codex 一键导入 | 本机现有 `~/.agents/skills` 正确被发现、可按全局/项目启停、支持 `/` 触发并在 Agent Loop 中正确生效 |
| **M5：MCP 系统与游戏引擎预置** | `gda-mcp` 基于 `rmcp` 支持 `stdio` 与 `Streamable HTTP/SSE`；工具命名空间注入 Agent Loop；Settings MCP 页 + Unity/Blender/Unreal 预设模板 + 外部工具一键导入 | 至少实测连通 1 个本地 `stdio` MCP 与 1 个 HTTP/游戏引擎 MCP（如 UnityMCP 或 BlenderMCP），Agent 可成功发现并调用 MCP 工具 |
| **M6：Windows 打磨与发布验证** | 快捷键系统、托盘常驻、性能压测（长会话虚拟滚动）、边界错误处理、Tauri MSI/NSIS 安装包构建与冷启动冒烟测试 | `cargo test --workspace` 全绿、`cargo clippy --workspace -- -D warnings` 零警告、`pnpm typecheck && pnpm build` 通过、`tauri build` 成功产出 Windows 安装包 |

---

## 11. 风险清单与 Windows 专项注意事项

1. **Windows 进程树残留**：Agent 执行 `run_command`（如 `dotnet build`、Unity CLI、Python 脚本）被取消时，仅 `kill()` 父 shell 会留下孤儿子进程。必须在 `gda-tools` 中使用 Windows Job Object (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`) 绑定子进程组，保证 Stop 时彻底清理。
2. **Windows 路径与编码陷阱**：
   - `std::fs::canonicalize` 在 Windows 会返回 `\\?\C:\...` 前缀，需统一使用 `dunce::canonicalize` 避免传给外部 CLI/Git/MCP 时报错。
   - PowerShell 默认输出可能受系统代码页影响，执行前强制设置 `[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new()` 与 `PYTHONUTF8=1`。
3. **游戏工程超大目录性能**：Unity/Unreal 工程常含数十万缓存与二进制资产文件；文件树、Grep、文件监听器（`notify`）必须默认排除引擎缓存目录，且文件树采用懒加载（按目录展开请求）。
4. **`async-openai` 对非官方 BYOK 中转站的容错**：部分兼容端点在流式响应末尾缺少 `usage` 或返回非标准 `reasoning_content` / 空 `choices` 数组；在 `gda-llm` 中应对 SSE 响应反序列化层做好宽容解析与单元测试覆盖。
5. **Redis 在 Windows 环境的不确定性**：开发与最终用户机器可能未安装 Redis，或 Redis 跑在 Docker/WSL 中存在短暂断连；所有对 `RuntimeStore` 的调用不得导致主链路 panic，断连时自动回退内存模式并打警告日志。
6. **大会话前端渲染帧率**：单次游戏开发排障会话可能包含 50+ 工具调用与长日志；消息列表必须使用虚拟滚动，工具输出默认截断预览（展开时再按需加载完整结果）。
