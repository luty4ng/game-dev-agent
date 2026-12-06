<div align="center">
  <img src="src-tauri/icons/128x128.png" alt="GameDev Agent" width="76" height="76" />
  <h1>GameDev Agent</h1>
  <p>
    <strong>面向 Windows 桌面端的纯 Rust 游戏开发 Agent 工作台</strong><br />
    对话工作台 · 常驻智能 Bot · ComfyUI 风格可视化工作流画布 · 游戏引擎 MCP 集成
  </p>
  <p>
    <a href="#核心模块">核心模块</a> •
    <a href="#技术架构">技术架构</a> •
    <a href="#快速开始">快速开始</a> •
    <a href="#构建安装包">构建安装包</a> •
    <a href="#安全与工程约束">安全与工程约束</a>
  </p>
</div>

**GameDev Agent** 是一款专为游戏研发打造的 Windows 原生桌面端 AI 工作台，基于 **Rust + Tauri 2 + 内嵌 `poem` + Vue 3** 构建。核心 Agent Loop、MCP 客户端、DAG 工作流引擎与 Bot 调度器全部以纯 Rust 实现，无任何 Node/Python Sidecar 依赖，默认屏蔽 Unity / Unreal / Godot 庞大的构建缓存与二进制资产目录。

---

## 核心模块

工作台采用最左侧固定导航轨（支持 `Ctrl+1` / `Ctrl+2` / `Ctrl+3` 瞬切，切换时后台对话流与终端会话保持运行）：

### 1. 对话工作台（`Ctrl+1`）
- **多工程与会话树**：自动识别 Unity / Unreal / Godot / Web 工程；支持会话置顶、归档、任意消息节点分支（Branch）、全文搜索与上下文自动/手动压缩。
- **可控流式 Agent Loop**：支持深度推理思考链折叠、工具调用分组聚合、三级权限控制（`每次询问` / `自动编辑` / `全自动`）与高危操作内联审批卡片（带统一 Diff 预览）。
- **右侧集成 WorkPanel**：工程文件树、CodeMirror 6 只读预览、Git 变更 Diff 审查以及原生 Windows ConPTY（xterm.js）集成终端。
- **灵活的 AI 服务接入**：启动时不预置任何默认服务商或模型；支持 **订阅登录**（OpenRouter PKCE 一键浏览器授权、GitHub Copilot 设备码授权、本机 CLI 凭证显式导入）以及 25+ 主流模型商的 **API 密钥预设地址**（含自定义端点与本地 Ollama）。

### 2. 智能 Bot（`Ctrl+2`）
- **文件化人格与长期记忆**：每个 Bot 拥有独立家目录，自动维护可读可编辑的 `SOUL.md`（职责、风格与绝对禁区）与 `MEMORY.md`（长期记忆），支持按需同步至工程内 `.agents/bots/`。
- **六态待办队列与收件箱**：内置 `待规划` / `执行中` / `等待中` / `需你处理` / `已完成` / `已取消` 六态任务管理；需人工拍板的事项聚合到全局「需你处理收件箱」，并在左侧导航轨显示未读角标。
- **定时调度与工作流联动**：内置 Rust 后台调度器，支持 Cron / 间隔表达式、一次性计划与本地 Webhook 唤醒，触发器可直接绑定并执行可视化工作流。

### 3. 可视化工作流画布（`Ctrl+3`）
- **类 ComfyUI 节点画布**：基于 `@vue-flow/core` 构建的暗色点阵画布，支持无限缩放/平移、小地图、强类型端口连线与节点实时运行状态晕环。
- **10 类游戏研发核心节点**：`文本输入`、`文件选择器`、`模型对话`、`自主 Agent`、`结构化提取`、`工程文件读写`、`脚本命令`、`MCP 引擎工具`、`条件分支 / 批处理`、`审批门 / 结果输出`。
- **纯 Rust DAG 执行引擎**：Kahn 拓扑分层并发执行、环路检测、条件分支跳过、节点级有限重试（0–5 次）、人工审批暂停与编辑后放行、SSE 逐节点实时推送。
- **无密钥分享**：支持 `.gda-flow.json` 导入导出，严格剥离任何 API 密钥，仅保留服务商/模型引用。

### 4. 技能库与游戏引擎 MCP 扩展
- **标准 `SKILL.md` 发现**：自动扫描全局 `~/.agents/skills` 与项目 `.agents/skills`（项目级覆盖全局），支持输入框 `/` 快捷调用及从外部桌面助手目录导入。
- **内置 `rmcp` 客户端**：支持 `stdio`、`Streamable HTTP` 与 `SSE`，内置 Unity / Blender / Unreal 一键模板与 JSON 批量导入。

---

## 技术架构

```text
game-dev-agent/
├── crates/
│   ├── gda-core/       # 领域模型、错误类型、流式事件与 v2 Bot/Workflow 定义
│   ├── gda-storage/    # SQLite (sqlx + WAL) 持久化、Windows Keyring、Redis/内存双态运行时
│   ├── gda-llm/        # 基于 async-openai 的流式 LLM 适配层（Chat Completions & Responses）
│   ├── gda-tools/      # 8 个工作区内置工具、Windows Job Object 进程树清理与路径越界拦截
│   ├── gda-mcp/        # 纯 Rust rmcp 客户端与工具命名空间路由
│   ├── gda-skills/     # SKILL.md 解析、分层扫描与外部导入
│   ├── gda-agent/      # 可控多轮 Agent Loop 状态机、审批中心与上下文压缩
│   └── gda-server/     # 内嵌 poem 本地 HTTP/SSE/WS 服务、OAuth 回调、Bot 调度与 DAG 引擎
├── src-tauri/          # Tauri 2 Windows 宿主、系统托盘与原生窗口/文件对话框桥接
├── src/                # Vite + TypeScript + Vue 3 + Tailwind CSS v4 + Pinia + Vue Flow 前端
└── docs/               # 架构与演进执行文档
```

> [!NOTE]
> Redis 并非强制依赖。后端通过 `RuntimeStore` 抽象在未配置或未启动外部 Redis 时自动无感降级为内置内存运行时，确保开箱即用。

---

## 快速开始

### 环境要求

| 工具 | 最低版本 | 说明 |
| --- | --- | --- |
| Windows | Windows 10 / 11 (x64) | 依赖 WebView2、ConPTY 与 Windows Credential Manager |
| Rust | `1.88+` | 需安装 `rustfmt` 与 `clippy` |
| Node.js | `20+` | 推荐 `22+` / `24+` |
| pnpm | `10+` | 仓库使用 `pnpm@12` |

### 本地开发

```powershell
# 1. 安装前端依赖
pnpm install

# 2. 启动 Tauri 桌面开发模式（自动拉起内嵌 Rust poem 后端与 Vite 热重载）
pnpm tauri dev
```

### 质量检查

```powershell
# Rust 侧
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# 前端侧
pnpm typecheck
pnpm build
```

---

## 构建安装包

```powershell
# 构建独立 Release EXE 与 NSIS 安装包
pnpm tauri build --bundles nsis
```

构建完成后产物位于：
- 独立可执行文件：`target/release/game-dev-agent.exe`
- Windows 安装包：`target/release/bundle/nsis/GameDev Agent_0.1.0_x64-setup.exe`

---

## 安全与工程约束

> [!IMPORTANT]
> 本项目默认遵循桌面端最小权限与零明文凭据原则：

- **凭据安全**：全部 BYOK API 密钥、订阅令牌与敏感 Header 仅加密存入 Windows Credential Manager，绝不明文写入 SQLite、导出 JSON 或日志。
- **本地服务鉴权**：内嵌 `poem` 服务仅绑定 `127.0.0.1` 随机空闲端口，全部 HTTP / SSE / WebSocket 路由强制校验每次启动生成的 256-bit 随机 Bearer Token 与本地 Origin。
- **工作区与进程边界**：所有文件读写经 `dunce::canonicalize` 校验工作区边界；终端命令绑定 Windows Job Object，取消任务时同步回收整棵子进程树；PowerShell 输出强制 UTF-8。
- **游戏工程性能优化**：文件检索与目录树默认忽略 Unity (`Library/`, `Temp/`, `Obj/`, `Logs/`)、Unreal (`Intermediate/`, `Saved/`, `Binaries/`, `DerivedDataCache/`)、Godot (`.godot/`) 及大体积二进制资产。

---

## 设计文档

- [v1 总体架构与实施计划](docs/IMPLEMENTATION_PLAN.md)
- [v2 多模块演进规划（导航框架 · 智能 Bot · 可视化工作流画布）](docs/V2_MODULES_PLAN.md)
