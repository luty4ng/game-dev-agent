# AGENTS.md

本仓库为 **GameDev Agent (v1)** —— 面向 Windows 桌面端的游戏开发 Agent 工作台。  
在开始任何架构设计或编码前，**必须先完整阅读** [docs/IMPLEMENTATION_PLAN.md](./docs/IMPLEMENTATION_PLAN.md)。

## 1. 不可变更的技术栈约束

- **目标平台**：Windows 桌面端（Win10/Win11 x64）
- **桌面宿主与后端**：Rust + Tauri 2 + 内嵌 `poem`（本地 HTTP / SSE / WebSocket 服务）
- **Agent 层**：纯 Rust 内核，优先使用 `async-openai` 实现可控 Agent Loop（支持 OpenAI Chat Completions + Responses API + 自定义 BaseURL 的 BYOK），禁止引入 Node/Python Sidecar 跑 Agent Loop
- **持久化与热态存储**：SQLite（`sqlx` + WAL，真源）+ Redis（`redis-rs`，流式事件/锁/取消/缓存），必须通过 `RuntimeStore` Trait 提供自动内存降级，避免未启动 Redis 时崩溃
- **MCP 与 Skill**：Rust `rmcp`（`stdio` + `Streamable HTTP/SSE`）；标准 `SKILL.md`（全局 `~/.agents/skills` + 项目 `.agents/skills`）
- **前端**：Vite + TypeScript + Vue 3 + Tailwind CSS v4 + Reka UI + Pinia + Shiki + KaTeX + Mermaid + CodeMirror 6 + xterm.js
- **UI/UX 参考**：高度对齐本地 `PI-Desktop v0.24.0` 的极简三栏工作台质感与核心功能完备性（Token 定义见 `docs/IMPLEMENTATION_PLAN.md` 第 9.3 节）

## 2. v1 范围红线

- **必须包含**：项目/会话/分支/归档、流式富文本对话（思考链与工具分组折叠、审批卡片、会话搜索、上下文压缩）、Composer（模型/3 级权限/附件/Slash）、WorkPanel（文件预览、Diff Review、ConPTY 终端）、设置中心（BYOK、Skills、MCP + Unity/Blender/Unreal 预设、外观、权限/Shell、快捷键、系统/Redis）。
- **明确不做（延后 v2）**：实时语音（LiveVoice）、Computer Use、定时任务（Scheduled）、第三方 UI 插件宿主（Plugin Host）、跨端配置同步（Config Sync）。

## 3. 安全与 Windows 工程规范

1. **API Key 安全**：所有 BYOK API Key 与 MCP 敏感 Header 必须存入 Windows Credential Manager / DPAPI，禁止明文写入 SQLite 或日志。
2. **本地服务鉴权**：内嵌 `poem` 仅监听 `127.0.0.1`，全部路由（含 SSE / WS）强制校验启动随机 Token 与 Origin。
3. **路径与进程安全**：Windows 路径规范化统一使用 `dunce::canonicalize` 并校验工作区边界；`run_command` 必须绑定 Windows Job Object，确保 Cancel 时清理整棵进程树；PowerShell 输出强制 UTF-8。
4. **游戏工程性能**：默认忽略 Unity (`Library/`, `Temp/`, `Obj/`, `Logs/`)、Unreal (`Intermediate/`, `Saved/`, `Binaries/`, `DerivedDataCache/`)、Godot (`.godot/`) 及大二进制文件。

## 4. 里程碑执行与质量门禁

严格按照 `docs/IMPLEMENTATION_PLAN.md` 第 10 节的 **M0 → M6** 顺序推进。每个里程碑完成后必须通过以下检查：

```powershell
# Rust 侧
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# 前端侧
pnpm typecheck
pnpm build
```
