//! Persistent Intelligent Bots routes, Bot Home (`SOUL.md` / `MEMORY.md`),
//! six-state work items, Cron/Once/Webhook triggers, and background scheduler.

use std::path::{Path, PathBuf};

use gda_agent::StartRunInput;
use gda_core::{
    BotConfig, BotItem, BotItemStatus, BotRun, BotTrigger, BotTriggerKind, GdaError,
    PermissionMode, Session, SessionStatus, new_id, now_ms,
};
use gda_storage::RuntimeStore;
use poem::http::StatusCode;
use poem::web::{Data, Json, Path as RoutePath, Query};
use poem::{IntoResponse, Response, handler};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use tracing::{info, warn};

use crate::state::{AppState, error_response};
use crate::workflow_engine::start_workflow_run;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateBotInput {
    pub name: String,
    pub avatar: Option<String>,
    #[serde(default)]
    pub role_tag: String,
    pub project_id: Option<String>,
    pub provider_id: Option<String>,
    pub model_id: Option<String>,
    #[serde(default)]
    pub permission_mode: PermissionMode,
    #[serde(default)]
    pub project_sync_enabled: bool,
    pub soul_markdown: Option<String>,
    pub memory_markdown: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateBotInput {
    pub name: Option<String>,
    pub avatar: Option<String>,
    pub role_tag: Option<String>,
    pub project_id: Option<Option<String>>,
    pub provider_id: Option<Option<String>>,
    pub model_id: Option<Option<String>>,
    pub permission_mode: Option<PermissionMode>,
    pub project_sync_enabled: Option<bool>,
    pub enabled_skills: Option<Vec<String>>,
    pub enabled_mcp: Option<Vec<String>>,
    pub muted: Option<bool>,
    pub enabled: Option<bool>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotHomeFiles {
    pub soul_markdown: String,
    pub memory_markdown: String,
    pub home_dir: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppendMemoryInput {
    pub line: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotItemsQuery {
    pub bot_id: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateBotItemInput {
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub done_means: String,
    #[serde(default)]
    pub status: BotItemStatus,
    #[serde(default)]
    pub choices: Vec<String>,
    #[serde(default)]
    pub wake_immediately: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateBotItemInput {
    pub title: Option<String>,
    pub description: Option<String>,
    pub done_means: Option<String>,
    pub status: Option<BotItemStatus>,
    pub choices: Option<Vec<String>>,
    pub snoozed_until: Option<Option<i64>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RespondBotItemInput {
    pub reply: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateTriggerInput {
    #[serde(default)]
    pub kind: BotTriggerKind,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub schedule_expr: String,
    #[serde(default)]
    pub prompt_template: String,
    pub target_workflow_id: Option<String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateTriggerInput {
    pub label: Option<String>,
    pub schedule_expr: Option<String>,
    pub prompt_template: Option<String>,
    pub target_workflow_id: Option<Option<String>>,
    pub enabled: Option<bool>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WakeBotInput {
    pub prompt: Option<String>,
    pub item_id: Option<String>,
    pub trigger_id: Option<String>,
}

const fn default_true() -> bool {
    true
}

fn generate_webhook_token() -> String {
    let mut bytes = [0u8; 16];
    rand::rng().fill_bytes(&mut bytes);
    format!("wh_{}", hex::encode(bytes))
}

fn default_soul(name: &str, role_tag: &str) -> String {
    let role = if role_tag.trim().is_empty() {
        "游戏开发常驻助手"
    } else {
        role_tag.trim()
    };
    format!(
        "# {name} · 人格与边界设定\n\n\
         你是 **{name}**，专注于 **{role}**。\n\n\
         ## 职责\n\
         - 主动巡检工程状态、定位问题，并给出可直接落地的修复建议。\n\
         - 遇到需要主人拍板的方案取舍时，简明列出 2–3 个选项与利弊。\n\n\
         ## 沟通风格\n\
         - 使用简洁清晰的中文，先给结论和关键路径，再附细节。\n\n\
         ## 绝对禁区\n\
         - 未经授权不得删除资产目录、回滚未提交代码或修改发布配置。\n"
    )
}

fn default_memory(name: &str) -> String {
    format!(
        "# {name} · 长期记忆\n\n\
         - 记录该工程的构建规范、常见报错根因与主人偏好。\n"
    )
}

fn ensure_home_files(
    home_dir: &Path,
    name: &str,
    role_tag: &str,
    soul: Option<&str>,
    mem: Option<&str>,
) {
    let _ = std::fs::create_dir_all(home_dir);
    let soul_path = home_dir.join("SOUL.md");
    let mem_path = home_dir.join("MEMORY.md");
    if let Some(s) = soul {
        let _ = std::fs::write(&soul_path, s);
    } else if !soul_path.exists() {
        let _ = std::fs::write(&soul_path, default_soul(name, role_tag));
    }
    if let Some(m) = mem {
        let _ = std::fs::write(&mem_path, m);
    } else if !mem_path.exists() {
        let _ = std::fs::write(&mem_path, default_memory(name));
    }
}

fn read_home_files(bot: &BotConfig) -> BotHomeFiles {
    let dir = PathBuf::from(&bot.home_dir);
    ensure_home_files(&dir, &bot.name, &bot.role_tag, None, None);
    let soul = std::fs::read_to_string(dir.join("SOUL.md"))
        .unwrap_or_else(|_| default_soul(&bot.name, &bot.role_tag));
    let mem = std::fs::read_to_string(dir.join("MEMORY.md"))
        .unwrap_or_else(|_| default_memory(&bot.name));
    BotHomeFiles {
        soul_markdown: soul,
        memory_markdown: mem,
        home_dir: bot.home_dir.clone(),
    }
}

async fn sync_home_to_project_if_enabled(state: &AppState, bot: &BotConfig, soul: &str, mem: &str) {
    if !bot.project_sync_enabled {
        return;
    }
    let Some(pid) = bot.project_id.as_deref() else {
        return;
    };
    if let Ok(Some(proj)) = state.db.get_project(pid).await {
        let slug: String = bot
            .name
            .chars()
            .map(|c| if c.is_alphanumeric() { c } else { '-' })
            .collect();
        let target = PathBuf::from(&proj.root_path)
            .join(".agents")
            .join("bots")
            .join(slug.trim_matches('-'));
        let _ = std::fs::create_dir_all(&target);
        let _ = std::fs::write(target.join("SOUL.md"), soul);
        let _ = std::fs::write(target.join("MEMORY.md"), mem);
    }
}

/// Computes the next UTC epoch ms for simple interval/cron/once expressions.
/// Supports:
/// - `every:Nm` / `every:Nh` (e.g. `every:30m`, `every:2h`)
/// - `*/N * * * *` (every N minutes)
/// - `M H * * *` (daily at H:M UTC or local offset)
/// - RFC3339 timestamp for `BotTriggerKind::Once`
#[must_use]
pub fn compute_next_fire_ms(kind: BotTriggerKind, expr: &str, now: i64) -> Option<i64> {
    let trimmed = expr.trim();
    if trimmed.is_empty() || kind == BotTriggerKind::Webhook {
        return None;
    }
    if kind == BotTriggerKind::Once {
        if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(trimmed) {
            let ts = dt.timestamp_millis();
            return (ts > now).then_some(ts);
        }
        return None;
    }
    if let Some(rest) = trimmed.strip_prefix("every:") {
        if let Some(mins) = rest.strip_suffix('m').and_then(|s| s.parse::<i64>().ok()) {
            return Some(now + mins.max(1) * 60_000);
        }
        if let Some(hrs) = rest.strip_suffix('h').and_then(|s| s.parse::<i64>().ok()) {
            return Some(now + hrs.max(1) * 3_600_000);
        }
    }
    let parts: Vec<&str> = trimmed.split_whitespace().collect();
    if parts.len() == 5 {
        if let Some(step) = parts[0]
            .strip_prefix("*/")
            .and_then(|s| s.parse::<i64>().ok())
        {
            return Some(now + step.max(1) * 60_000);
        }
        if let (Ok(min), Ok(hour)) = (parts[0].parse::<u32>(), parts[1].parse::<u32>())
            && min < 60
            && hour < 24
        {
            let local_now = chrono::Local::now();
            if let Some(today_target) = local_now
                .date_naive()
                .and_hms_opt(hour, min, 0)
                .and_then(|ndt| ndt.and_local_timezone(chrono::Local).single())
            {
                let mut candidate = today_target.timestamp_millis();
                if candidate <= now {
                    candidate += 86_400_000;
                }
                return Some(candidate);
            }
        }
    }
    Some(now + 3_600_000)
}

/// Executes a single Bot wake-up (either invoking a bound Workflow DAG or launching an Agent run).
pub async fn execute_bot_wake(
    state: AppState,
    bot: BotConfig,
    prompt_override: Option<String>,
    item_id: Option<String>,
    trigger: Option<BotTrigger>,
) -> gda_core::Result<BotRun> {
    let now = now_ms();
    let run_id = new_id();

    // W4 Linkage: if trigger binds a visual workflow, launch the DAG directly!
    if let Some(ref trig) = trigger
        && let Some(wf_id) = trig.target_workflow_id.as_deref()
        && let Some(wf) = state.db.get_workflow(wf_id).await?
    {
        let inputs = serde_json::json!({
            "prompt": prompt_override.unwrap_or_else(|| trig.prompt_template.clone()),
            "botId": bot.id,
            "botName": bot.name,
        });
        let wf_run = start_workflow_run(state.clone(), wf.clone(), inputs).await?;
        let bot_run = BotRun {
            id: run_id,
            bot_id: bot.id.clone(),
            trigger_id: Some(trig.id.clone()),
            item_id,
            session_id: None,
            workflow_run_id: Some(wf_run.id.clone()),
            status: "running".into(),
            summary: format!("已触发关联工作流「{}」", wf.name),
            started_at: now,
            finished_at: None,
        };
        state.db.upsert_bot_run(&bot_run).await?;
        return Ok(bot_run);
    }

    // Standard Bot Agent wake-up with SOUL.md + MEMORY.md injected
    let home = read_home_files(&bot);
    let mut item_opt = if let Some(ref iid) = item_id {
        state.db.get_bot_item(iid).await?
    } else {
        None
    };

    let task_prompt = prompt_override
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            trigger
                .as_ref()
                .map(|t| t.prompt_template.clone())
                .filter(|s| !s.trim().is_empty())
        })
        .or_else(|| {
            item_opt
                .as_ref()
                .map(|i| format!("{}\n{}", i.title, i.description))
        })
        .unwrap_or_else(|| "请按你的职责巡检当前绑定工程，并汇报需要关注的问题。".into());

    let session_id = item_opt
        .as_ref()
        .and_then(|i| i.session_id.clone())
        .unwrap_or_else(new_id);

    if state.db.get_session(&session_id).await?.is_none() {
        let session = Session {
            id: session_id.clone(),
            project_id: bot.project_id.clone(),
            parent_session_id: None,
            forked_from_msg_id: None,
            title: format!("Bot · {}", bot.name),
            permission_mode: bot.permission_mode,
            provider_id: bot.provider_id.clone(),
            model_id: bot.model_id.clone(),
            status: SessionStatus::Idle,
            archived: false,
            pinned: false,
            context_tokens_used: 0,
            context_tokens_max: 128_000,
            created_at: now,
            updated_at: now,
        };
        state.db.upsert_session(&session).await?;
    }

    if let Some(ref mut item) = item_opt {
        item.status = BotItemStatus::Working;
        item.session_id = Some(session_id.clone());
        item.last_activity_at = now;
        item.updated_at = now;
        let _ = state.db.upsert_bot_item(item).await;
    }

    let enriched_prompt = format!(
        "[Bot 人格设定 SOUL.md]\n{}\n\n[Bot 长期记忆 MEMORY.md]\n{}\n\n[本次唤醒任务]\n{}",
        home.soul_markdown, home.memory_markdown, task_prompt
    );

    let mut bot_run = BotRun {
        id: run_id.clone(),
        bot_id: bot.id.clone(),
        trigger_id: trigger.as_ref().map(|t| t.id.clone()),
        item_id: item_id.clone(),
        session_id: Some(session_id.clone()),
        workflow_run_id: None,
        status: "running".into(),
        summary: task_prompt.chars().take(120).collect(),
        started_at: now,
        finished_at: None,
    };
    state.db.upsert_bot_run(&bot_run).await?;

    let start_res = state
        .agent
        .start_run(StartRunInput {
            session_id: session_id.clone(),
            prompt: enriched_prompt,
            attachments: Vec::new(),
            model_id: bot.model_id.clone(),
            permission_mode: Some(bot.permission_mode),
            enabled_skills: Vec::new(),
            activated_skill_bodies: Vec::new(),
        })
        .await;

    match start_res {
        Ok(_started) => {
            // Monitor completion in background to mark BotRun / BotItem settled
            let bg_state = state.clone();
            let bg_run = bot_run.clone();
            let bg_sid = session_id.clone();
            let bg_item_id = item_id.clone();
            tokio::spawn(async move {
                loop {
                    if bg_state.agent.active_run_for_session(&bg_sid).is_none() {
                        break;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
                }
                let mut finished_run = bg_run;
                finished_run.status = "succeeded".into();
                finished_run.finished_at = Some(now_ms());
                if let Ok(msgs) = bg_state.db.list_messages(&bg_sid).await
                    && let Some(last) = msgs
                        .iter()
                        .rev()
                        .find(|m| m.role == gda_core::MessageRole::Assistant)
                {
                    let snippet: String = last
                        .content
                        .iter()
                        .filter_map(|b| match b {
                            gda_core::ContentBlock::Text { text } => Some(text.as_str()),
                            _ => None,
                        })
                        .collect::<Vec<_>>()
                        .join(" ")
                        .chars()
                        .take(180)
                        .collect();
                    if !snippet.is_empty() {
                        finished_run.summary = snippet;
                    }
                }
                let _ = bg_state.db.upsert_bot_run(&finished_run).await;
                if let Some(iid) = bg_item_id
                    && let Ok(Some(mut item)) = bg_state.db.get_bot_item(&iid).await
                    && item.status == BotItemStatus::Working
                {
                    item.status = BotItemStatus::NeedsYou;
                    item.last_activity_at = now_ms();
                    item.updated_at = now_ms();
                    let _ = bg_state.db.upsert_bot_item(&item).await;
                }
            });
            Ok(bot_run)
        }
        Err(err) => {
            bot_run.status = "failed".into();
            bot_run.summary = err.to_string();
            bot_run.finished_at = Some(now_ms());
            let _ = state.db.upsert_bot_run(&bot_run).await;
            if let Some(mut item) = item_opt {
                item.status = BotItemStatus::NeedsYou;
                item.last_activity_at = now_ms();
                item.updated_at = now_ms();
                let _ = state.db.upsert_bot_item(&item).await;
            }
            Err(err)
        }
    }
}

/// Spawns the lightweight background scheduler that checks due Bot Cron/Once triggers every 20s.
pub fn spawn_bot_scheduler(state: AppState) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(20));
        loop {
            interval.tick().await;
            let now = now_ms();
            let Ok(triggers) = state.db.list_bot_triggers(None).await else {
                continue;
            };
            for mut trig in triggers {
                if !trig.enabled || trig.kind == BotTriggerKind::Webhook {
                    continue;
                }
                let Some(next_at) = trig.next_fire_at else {
                    continue;
                };
                if next_at > now {
                    continue;
                }
                let lock_key = format!("bot_trigger:{}", trig.id);
                let Ok(acquired) = state
                    .runtime
                    .acquire_session_lock(&lock_key, "scheduler")
                    .await
                else {
                    continue;
                };
                if !acquired {
                    continue;
                }

                trig.last_fired_at = Some(now);
                if trig.kind == BotTriggerKind::Once {
                    trig.enabled = false;
                    trig.next_fire_at = None;
                } else {
                    trig.next_fire_at = compute_next_fire_ms(trig.kind, &trig.schedule_expr, now);
                }
                let _ = state.db.upsert_bot_trigger(&trig).await;

                if let Ok(Some(bot)) = state.db.get_bot(&trig.bot_id).await
                    && bot.enabled
                {
                    info!(bot_id = %bot.id, trigger_id = %trig.id, "scheduled Bot trigger firing");
                    if let Err(err) =
                        execute_bot_wake(state.clone(), bot, None, None, Some(trig)).await
                    {
                        warn!(error = %err, "scheduled Bot wake failed");
                    }
                }
                let _ = state
                    .runtime
                    .release_session_lock(&lock_key, "scheduler")
                    .await;
            }
        }
    });
}

// ==================== HTTP Handlers ====================

#[handler]
pub async fn list_bots(Data(state): Data<&AppState>) -> Response {
    match state.db.list_bots().await {
        Ok(list) => Json(list).into_response(),
        Err(err) => error_response(err),
    }
}

#[handler]
pub async fn create_bot(
    Data(state): Data<&AppState>,
    Json(input): Json<CreateBotInput>,
) -> Response {
    if input.name.trim().is_empty() {
        return error_response(GdaError::InvalidInput("Bot 名称不能为空".into()));
    }
    let id = new_id();
    let now = now_ms();
    let home_dir = state.data_dir.join("bots").join(&id);
    ensure_home_files(
        &home_dir,
        input.name.trim(),
        &input.role_tag,
        input.soul_markdown.as_deref(),
        input.memory_markdown.as_deref(),
    );

    let avatar = input
        .avatar
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| {
            input
                .name
                .trim()
                .chars()
                .next()
                .map(|c| c.to_string())
                .unwrap_or_else(|| "B".into())
        });

    let bot = BotConfig {
        id,
        name: input.name.trim().to_owned(),
        avatar,
        role_tag: input.role_tag.trim().to_owned(),
        project_id: input.project_id,
        provider_id: input.provider_id,
        model_id: input.model_id,
        permission_mode: input.permission_mode,
        home_dir: home_dir.to_string_lossy().to_string(),
        project_sync_enabled: input.project_sync_enabled,
        enabled_skills: Vec::new(),
        enabled_mcp: Vec::new(),
        muted: false,
        enabled: true,
        created_at: now,
        updated_at: now,
    };

    if let Err(err) = state.db.upsert_bot(&bot).await {
        return error_response(err);
    }
    let home = read_home_files(&bot);
    sync_home_to_project_if_enabled(state, &bot, &home.soul_markdown, &home.memory_markdown).await;

    (StatusCode::CREATED, Json(bot)).into_response()
}

#[handler]
pub async fn update_bot(
    Data(state): Data<&AppState>,
    RoutePath(id): RoutePath<String>,
    Json(input): Json<UpdateBotInput>,
) -> Response {
    let mut bot = match state.db.get_bot(&id).await {
        Ok(Some(b)) => b,
        Ok(None) => return error_response(GdaError::NotFound(format!("bot {id}"))),
        Err(err) => return error_response(err),
    };
    if let Some(v) = input.name {
        bot.name = v.trim().to_owned();
    }
    if let Some(v) = input.avatar {
        bot.avatar = v;
    }
    if let Some(v) = input.role_tag {
        bot.role_tag = v;
    }
    if let Some(v) = input.project_id {
        bot.project_id = v;
    }
    if let Some(v) = input.provider_id {
        bot.provider_id = v;
    }
    if let Some(v) = input.model_id {
        bot.model_id = v;
    }
    if let Some(v) = input.permission_mode {
        bot.permission_mode = v;
    }
    if let Some(v) = input.project_sync_enabled {
        bot.project_sync_enabled = v;
    }
    if let Some(v) = input.enabled_skills {
        bot.enabled_skills = v;
    }
    if let Some(v) = input.enabled_mcp {
        bot.enabled_mcp = v;
    }
    if let Some(v) = input.muted {
        bot.muted = v;
    }
    if let Some(v) = input.enabled {
        bot.enabled = v;
    }
    bot.updated_at = now_ms();

    match state.db.upsert_bot(&bot).await {
        Ok(()) => Json(bot).into_response(),
        Err(err) => error_response(err),
    }
}

#[handler]
pub async fn delete_bot(
    Data(state): Data<&AppState>,
    RoutePath(id): RoutePath<String>,
) -> Response {
    if let Ok(Some(bot)) = state.db.get_bot(&id).await {
        let _ = std::fs::remove_dir_all(&bot.home_dir);
    }
    match state.db.delete_bot(&id).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(err) => error_response(err),
    }
}

#[handler]
pub async fn get_bot_home(
    Data(state): Data<&AppState>,
    RoutePath(id): RoutePath<String>,
) -> Response {
    let bot = match state.db.get_bot(&id).await {
        Ok(Some(b)) => b,
        Ok(None) => return error_response(GdaError::NotFound(format!("bot {id}"))),
        Err(err) => return error_response(err),
    };
    Json(read_home_files(&bot)).into_response()
}

#[handler]
pub async fn save_bot_home(
    Data(state): Data<&AppState>,
    RoutePath(id): RoutePath<String>,
    Json(input): Json<BotHomeFiles>,
) -> Response {
    let bot = match state.db.get_bot(&id).await {
        Ok(Some(b)) => b,
        Ok(None) => return error_response(GdaError::NotFound(format!("bot {id}"))),
        Err(err) => return error_response(err),
    };
    let dir = PathBuf::from(&bot.home_dir);
    let _ = std::fs::create_dir_all(&dir);
    if let Err(err) = std::fs::write(dir.join("SOUL.md"), &input.soul_markdown) {
        return error_response(GdaError::Storage(format!("写入 SOUL.md 失败: {err}")));
    }
    if let Err(err) = std::fs::write(dir.join("MEMORY.md"), &input.memory_markdown) {
        return error_response(GdaError::Storage(format!("写入 MEMORY.md 失败: {err}")));
    }
    sync_home_to_project_if_enabled(state, &bot, &input.soul_markdown, &input.memory_markdown)
        .await;
    Json(read_home_files(&bot)).into_response()
}

#[handler]
pub async fn append_bot_memory(
    Data(state): Data<&AppState>,
    RoutePath(id): RoutePath<String>,
    Json(input): Json<AppendMemoryInput>,
) -> Response {
    let bot = match state.db.get_bot(&id).await {
        Ok(Some(b)) => b,
        Ok(None) => return error_response(GdaError::NotFound(format!("bot {id}"))),
        Err(err) => return error_response(err),
    };
    let line = input.line.trim();
    if line.is_empty() {
        return error_response(GdaError::InvalidInput("记忆内容不能为空".into()));
    }
    let mut home = read_home_files(&bot);
    let stamp = chrono::Local::now().format("%Y-%m-%d %H:%M");
    home.memory_markdown
        .push_str(&format!("\n- [{stamp}] {line}\n"));
    let _ = std::fs::write(
        PathBuf::from(&bot.home_dir).join("MEMORY.md"),
        &home.memory_markdown,
    );
    sync_home_to_project_if_enabled(state, &bot, &home.soul_markdown, &home.memory_markdown).await;
    Json(home).into_response()
}

#[handler]
pub async fn list_bot_items(
    Data(state): Data<&AppState>,
    Query(query): Query<BotItemsQuery>,
) -> Response {
    match state.db.list_bot_items(query.bot_id.as_deref()).await {
        Ok(items) => Json(items).into_response(),
        Err(err) => error_response(err),
    }
}

#[handler]
pub async fn create_bot_item(
    Data(state): Data<&AppState>,
    RoutePath(bot_id): RoutePath<String>,
    Json(input): Json<CreateBotItemInput>,
) -> Response {
    let bot = match state.db.get_bot(&bot_id).await {
        Ok(Some(b)) => b,
        Ok(None) => return error_response(GdaError::NotFound(format!("bot {bot_id}"))),
        Err(err) => return error_response(err),
    };
    if input.title.trim().is_empty() {
        return error_response(GdaError::InvalidInput("任务标题不能为空".into()));
    }
    let now = now_ms();
    let item = BotItem {
        id: new_id(),
        bot_id: bot.id.clone(),
        title: input.title.trim().to_owned(),
        description: input.description.trim().to_owned(),
        done_means: input.done_means.trim().to_owned(),
        status: input.status,
        choices: input.choices,
        snoozed_until: None,
        session_id: None,
        last_activity_at: now,
        created_at: now,
        updated_at: now,
    };
    if let Err(err) = state.db.upsert_bot_item(&item).await {
        return error_response(err);
    }
    if input.wake_immediately {
        let _ = execute_bot_wake(state.clone(), bot, None, Some(item.id.clone()), None).await;
        if let Ok(Some(updated)) = state.db.get_bot_item(&item.id).await {
            return (StatusCode::CREATED, Json(updated)).into_response();
        }
    }
    (StatusCode::CREATED, Json(item)).into_response()
}

#[handler]
pub async fn update_bot_item(
    Data(state): Data<&AppState>,
    RoutePath(item_id): RoutePath<String>,
    Json(input): Json<UpdateBotItemInput>,
) -> Response {
    let mut item = match state.db.get_bot_item(&item_id).await {
        Ok(Some(i)) => i,
        Ok(None) => return error_response(GdaError::NotFound(format!("bot item {item_id}"))),
        Err(err) => return error_response(err),
    };
    if let Some(v) = input.title {
        item.title = v;
    }
    if let Some(v) = input.description {
        item.description = v;
    }
    if let Some(v) = input.done_means {
        item.done_means = v;
    }
    if let Some(v) = input.status {
        item.status = v;
    }
    if let Some(v) = input.choices {
        item.choices = v;
    }
    if let Some(v) = input.snoozed_until {
        item.snoozed_until = v;
    }
    let now = now_ms();
    item.last_activity_at = now;
    item.updated_at = now;
    match state.db.upsert_bot_item(&item).await {
        Ok(()) => Json(item).into_response(),
        Err(err) => error_response(err),
    }
}

#[handler]
pub async fn delete_bot_item(
    Data(state): Data<&AppState>,
    RoutePath(item_id): RoutePath<String>,
) -> Response {
    match state.db.delete_bot_item(&item_id).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(err) => error_response(err),
    }
}

#[handler]
pub async fn respond_bot_item(
    Data(state): Data<&AppState>,
    RoutePath(item_id): RoutePath<String>,
    Json(input): Json<RespondBotItemInput>,
) -> Response {
    let mut item = match state.db.get_bot_item(&item_id).await {
        Ok(Some(i)) => i,
        Ok(None) => return error_response(GdaError::NotFound(format!("bot item {item_id}"))),
        Err(err) => return error_response(err),
    };
    let bot = match state.db.get_bot(&item.bot_id).await {
        Ok(Some(b)) => b,
        Ok(None) => return error_response(GdaError::NotFound("对应 Bot 不存在".into())),
        Err(err) => return error_response(err),
    };
    item.choices.clear();
    item.status = BotItemStatus::Working;
    item.last_activity_at = now_ms();
    item.updated_at = now_ms();
    let _ = state.db.upsert_bot_item(&item).await;

    let prompt = format!(
        "关于任务「{}」，主人的回复与决策是：{}",
        item.title,
        input.reply.trim()
    );
    match execute_bot_wake(
        state.clone(),
        bot,
        Some(prompt),
        Some(item.id.clone()),
        None,
    )
    .await
    {
        Ok(run) => Json(run).into_response(),
        Err(err) => error_response(err),
    }
}

#[handler]
pub async fn list_bot_triggers(
    Data(state): Data<&AppState>,
    RoutePath(bot_id): RoutePath<String>,
) -> Response {
    match state.db.list_bot_triggers(Some(&bot_id)).await {
        Ok(list) => Json(list).into_response(),
        Err(err) => error_response(err),
    }
}

#[handler]
pub async fn create_bot_trigger(
    Data(state): Data<&AppState>,
    RoutePath(bot_id): RoutePath<String>,
    Json(input): Json<CreateTriggerInput>,
) -> Response {
    let now = now_ms();
    let trigger = BotTrigger {
        id: new_id(),
        bot_id,
        kind: input.kind,
        label: if input.label.trim().is_empty() {
            "定时巡检".into()
        } else {
            input.label.trim().to_owned()
        },
        schedule_expr: input.schedule_expr.trim().to_owned(),
        prompt_template: input.prompt_template.trim().to_owned(),
        target_workflow_id: input.target_workflow_id,
        webhook_token: generate_webhook_token(),
        enabled: input.enabled,
        last_fired_at: None,
        next_fire_at: if input.enabled {
            compute_next_fire_ms(input.kind, &input.schedule_expr, now)
        } else {
            None
        },
        created_at: now,
    };
    match state.db.upsert_bot_trigger(&trigger).await {
        Ok(()) => (StatusCode::CREATED, Json(trigger)).into_response(),
        Err(err) => error_response(err),
    }
}

#[handler]
pub async fn update_bot_trigger(
    Data(state): Data<&AppState>,
    RoutePath(trigger_id): RoutePath<String>,
    Json(input): Json<UpdateTriggerInput>,
) -> Response {
    let mut trig = match state.db.get_bot_trigger(&trigger_id).await {
        Ok(Some(t)) => t,
        Ok(None) => return error_response(GdaError::NotFound("触发器不存在".into())),
        Err(err) => return error_response(err),
    };
    if let Some(v) = input.label {
        trig.label = v;
    }
    if let Some(v) = input.schedule_expr {
        trig.schedule_expr = v;
    }
    if let Some(v) = input.prompt_template {
        trig.prompt_template = v;
    }
    if let Some(v) = input.target_workflow_id {
        trig.target_workflow_id = v;
    }
    if let Some(v) = input.enabled {
        trig.enabled = v;
    }
    trig.next_fire_at = if trig.enabled {
        compute_next_fire_ms(trig.kind, &trig.schedule_expr, now_ms())
    } else {
        None
    };
    match state.db.upsert_bot_trigger(&trig).await {
        Ok(()) => Json(trig).into_response(),
        Err(err) => error_response(err),
    }
}

#[handler]
pub async fn delete_bot_trigger(
    Data(state): Data<&AppState>,
    RoutePath(trigger_id): RoutePath<String>,
) -> Response {
    match state.db.delete_bot_trigger(&trigger_id).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(err) => error_response(err),
    }
}

#[handler]
pub async fn wake_bot(
    Data(state): Data<&AppState>,
    RoutePath(bot_id): RoutePath<String>,
    Json(input): Json<WakeBotInput>,
) -> Response {
    let bot = match state.db.get_bot(&bot_id).await {
        Ok(Some(b)) => b,
        Ok(None) => return error_response(GdaError::NotFound(format!("bot {bot_id}"))),
        Err(err) => return error_response(err),
    };
    let trigger = if let Some(tid) = input.trigger_id.as_deref() {
        state.db.get_bot_trigger(tid).await.ok().flatten()
    } else {
        None
    };
    match execute_bot_wake(state.clone(), bot, input.prompt, input.item_id, trigger).await {
        Ok(run) => (StatusCode::CREATED, Json(run)).into_response(),
        Err(err) => error_response(err),
    }
}

#[handler]
pub async fn list_bot_runs(
    Data(state): Data<&AppState>,
    RoutePath(bot_id): RoutePath<String>,
) -> Response {
    match state.db.list_bot_runs(&bot_id, 30).await {
        Ok(runs) => Json(runs).into_response(),
        Err(err) => error_response(err),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cron_and_interval_parser_computes_future_timestamps() {
        let base = 1_700_000_000_000;
        assert_eq!(
            compute_next_fire_ms(BotTriggerKind::Cron, "*/15 * * * *", base),
            Some(base + 15 * 60_000)
        );
        assert_eq!(
            compute_next_fire_ms(BotTriggerKind::Cron, "every:2h", base),
            Some(base + 2 * 3_600_000)
        );
        assert_eq!(
            compute_next_fire_ms(BotTriggerKind::Webhook, "", base),
            None
        );
    }
}
