//! SQLite repository extensions for v2 Bots (items, triggers, runs) and Visual Workflows.

use std::collections::BTreeMap;

use gda_core::{
    BotConfig, BotItem, BotItemStatus, BotRun, BotTrigger, BotTriggerKind, GdaError,
    PermissionMode, Result, WorkflowDef, WorkflowGraph, WorkflowNodeRunState, WorkflowRun,
};
use serde_json::Value;
use sqlx::Row;

use crate::sqlite::SqliteStore;

fn map_err(err: sqlx::Error) -> GdaError {
    GdaError::Storage(err.to_string())
}

fn parse_perm(s: &str) -> PermissionMode {
    match s {
        "accept_edits" => PermissionMode::AcceptEdits,
        "auto" => PermissionMode::Auto,
        _ => PermissionMode::Ask,
    }
}

fn perm_str(mode: PermissionMode) -> &'static str {
    match mode {
        PermissionMode::Ask => "ask",
        PermissionMode::AcceptEdits => "accept_edits",
        PermissionMode::Auto => "auto",
    }
}

fn row_to_bot(row: &sqlx::sqlite::SqliteRow) -> Result<BotConfig> {
    let skills_raw: String = row.try_get("enabled_skills_json").map_err(map_err)?;
    let mcp_raw: String = row.try_get("enabled_mcp_json").map_err(map_err)?;
    let perm_raw: String = row.try_get("permission_mode").map_err(map_err)?;
    Ok(BotConfig {
        id: row.try_get("id").map_err(map_err)?,
        name: row.try_get("name").map_err(map_err)?,
        avatar: row.try_get("avatar").map_err(map_err)?,
        role_tag: row.try_get("role_tag").map_err(map_err)?,
        project_id: row.try_get("project_id").map_err(map_err)?,
        provider_id: row.try_get("provider_id").map_err(map_err)?,
        model_id: row.try_get("model_id").map_err(map_err)?,
        permission_mode: parse_perm(&perm_raw),
        home_dir: row.try_get("home_dir").map_err(map_err)?,
        project_sync_enabled: row
            .try_get::<i64, _>("project_sync_enabled")
            .map_err(map_err)?
            != 0,
        enabled_skills: serde_json::from_str(&skills_raw).unwrap_or_default(),
        enabled_mcp: serde_json::from_str(&mcp_raw).unwrap_or_default(),
        muted: row.try_get::<i64, _>("muted").map_err(map_err)? != 0,
        enabled: row.try_get::<i64, _>("enabled").map_err(map_err)? != 0,
        created_at: row.try_get("created_at").map_err(map_err)?,
        updated_at: row.try_get("updated_at").map_err(map_err)?,
    })
}

fn row_to_bot_item(row: &sqlx::sqlite::SqliteRow) -> Result<BotItem> {
    let status_raw: String = row.try_get("status").map_err(map_err)?;
    let choices_raw: String = row.try_get("choices_json").map_err(map_err)?;
    Ok(BotItem {
        id: row.try_get("id").map_err(map_err)?,
        bot_id: row.try_get("bot_id").map_err(map_err)?,
        title: row.try_get("title").map_err(map_err)?,
        description: row.try_get("description").map_err(map_err)?,
        done_means: row.try_get("done_means").map_err(map_err)?,
        status: BotItemStatus::parse(&status_raw),
        choices: serde_json::from_str(&choices_raw).unwrap_or_default(),
        snoozed_until: row.try_get("snoozed_until").map_err(map_err)?,
        session_id: row.try_get("session_id").map_err(map_err)?,
        last_activity_at: row.try_get("last_activity_at").map_err(map_err)?,
        created_at: row.try_get("created_at").map_err(map_err)?,
        updated_at: row.try_get("updated_at").map_err(map_err)?,
    })
}

fn row_to_bot_trigger(row: &sqlx::sqlite::SqliteRow) -> Result<BotTrigger> {
    let kind_raw: String = row.try_get("kind").map_err(map_err)?;
    Ok(BotTrigger {
        id: row.try_get("id").map_err(map_err)?,
        bot_id: row.try_get("bot_id").map_err(map_err)?,
        kind: BotTriggerKind::parse(&kind_raw),
        label: row.try_get("label").map_err(map_err)?,
        schedule_expr: row.try_get("schedule_expr").map_err(map_err)?,
        prompt_template: row.try_get("prompt_template").map_err(map_err)?,
        target_workflow_id: row.try_get("target_workflow_id").map_err(map_err)?,
        webhook_token: row.try_get("webhook_token").map_err(map_err)?,
        enabled: row.try_get::<i64, _>("enabled").map_err(map_err)? != 0,
        last_fired_at: row.try_get("last_fired_at").map_err(map_err)?,
        next_fire_at: row.try_get("next_fire_at").map_err(map_err)?,
        created_at: row.try_get("created_at").map_err(map_err)?,
    })
}

fn row_to_bot_run(row: &sqlx::sqlite::SqliteRow) -> Result<BotRun> {
    Ok(BotRun {
        id: row.try_get("id").map_err(map_err)?,
        bot_id: row.try_get("bot_id").map_err(map_err)?,
        trigger_id: row.try_get("trigger_id").map_err(map_err)?,
        item_id: row.try_get("item_id").map_err(map_err)?,
        session_id: row.try_get("session_id").map_err(map_err)?,
        workflow_run_id: row.try_get("workflow_run_id").map_err(map_err)?,
        status: row.try_get("status").map_err(map_err)?,
        summary: row.try_get("summary").map_err(map_err)?,
        started_at: row.try_get("started_at").map_err(map_err)?,
        finished_at: row.try_get("finished_at").map_err(map_err)?,
    })
}

fn row_to_workflow(row: &sqlx::sqlite::SqliteRow) -> Result<WorkflowDef> {
    let graph_raw: String = row.try_get("graph_json").map_err(map_err)?;
    let graph: WorkflowGraph = serde_json::from_str(&graph_raw).unwrap_or_default();
    Ok(WorkflowDef {
        id: row.try_get("id").map_err(map_err)?,
        name: row.try_get("name").map_err(map_err)?,
        description: row.try_get("description").map_err(map_err)?,
        project_id: row.try_get("project_id").map_err(map_err)?,
        schema_version: row.try_get("schema_version").map_err(map_err)?,
        graph,
        created_at: row.try_get("created_at").map_err(map_err)?,
        updated_at: row.try_get("updated_at").map_err(map_err)?,
    })
}

fn row_to_workflow_run(row: &sqlx::sqlite::SqliteRow) -> Result<WorkflowRun> {
    let inputs_raw: String = row.try_get("inputs_json").map_err(map_err)?;
    let outputs_raw: String = row.try_get("outputs_json").map_err(map_err)?;
    let states_raw: String = row.try_get("node_states_json").map_err(map_err)?;
    Ok(WorkflowRun {
        id: row.try_get("id").map_err(map_err)?,
        workflow_id: row.try_get("workflow_id").map_err(map_err)?,
        status: row.try_get("status").map_err(map_err)?,
        inputs: serde_json::from_str(&inputs_raw).unwrap_or(Value::Object(Default::default())),
        outputs: serde_json::from_str(&outputs_raw).unwrap_or(Value::Object(Default::default())),
        node_states: serde_json::from_str::<BTreeMap<String, WorkflowNodeRunState>>(&states_raw)
            .unwrap_or_default(),
        error: row.try_get("error").map_err(map_err)?,
        started_at: row.try_get("started_at").map_err(map_err)?,
        finished_at: row.try_get("finished_at").map_err(map_err)?,
    })
}

impl SqliteStore {
    // ==================== Bots ====================

    pub async fn list_bots(&self) -> Result<Vec<BotConfig>> {
        let rows = sqlx::query("SELECT * FROM bots ORDER BY updated_at DESC")
            .fetch_all(&self.pool)
            .await
            .map_err(map_err)?;
        rows.iter().map(row_to_bot).collect()
    }

    pub async fn get_bot(&self, id: &str) -> Result<Option<BotConfig>> {
        let row = sqlx::query("SELECT * FROM bots WHERE id = ?1")
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .map_err(map_err)?;
        row.as_ref().map(row_to_bot).transpose()
    }

    pub async fn upsert_bot(&self, bot: &BotConfig) -> Result<()> {
        let skills_json =
            serde_json::to_string(&bot.enabled_skills).unwrap_or_else(|_| "[]".into());
        let mcp_json = serde_json::to_string(&bot.enabled_mcp).unwrap_or_else(|_| "[]".into());
        sqlx::query(
            "INSERT INTO bots (
                id, name, avatar, role_tag, project_id, provider_id, model_id,
                permission_mode, home_dir, project_sync_enabled, enabled_skills_json,
                enabled_mcp_json, muted, enabled, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)
             ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                avatar = excluded.avatar,
                role_tag = excluded.role_tag,
                project_id = excluded.project_id,
                provider_id = excluded.provider_id,
                model_id = excluded.model_id,
                permission_mode = excluded.permission_mode,
                home_dir = excluded.home_dir,
                project_sync_enabled = excluded.project_sync_enabled,
                enabled_skills_json = excluded.enabled_skills_json,
                enabled_mcp_json = excluded.enabled_mcp_json,
                muted = excluded.muted,
                enabled = excluded.enabled,
                updated_at = excluded.updated_at",
        )
        .bind(&bot.id)
        .bind(&bot.name)
        .bind(&bot.avatar)
        .bind(&bot.role_tag)
        .bind(&bot.project_id)
        .bind(&bot.provider_id)
        .bind(&bot.model_id)
        .bind(perm_str(bot.permission_mode))
        .bind(&bot.home_dir)
        .bind(i64::from(bot.project_sync_enabled))
        .bind(skills_json)
        .bind(mcp_json)
        .bind(i64::from(bot.muted))
        .bind(i64::from(bot.enabled))
        .bind(bot.created_at)
        .bind(bot.updated_at)
        .execute(&self.pool)
        .await
        .map_err(map_err)?;
        Ok(())
    }

    pub async fn delete_bot(&self, id: &str) -> Result<()> {
        sqlx::query("DELETE FROM bots WHERE id = ?1")
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(map_err)?;
        Ok(())
    }

    // ==================== Bot Items ====================

    pub async fn list_bot_items(&self, bot_id: Option<&str>) -> Result<Vec<BotItem>> {
        let rows = if let Some(bid) = bot_id {
            sqlx::query("SELECT * FROM bot_items WHERE bot_id = ?1 ORDER BY updated_at DESC")
                .bind(bid)
                .fetch_all(&self.pool)
                .await
                .map_err(map_err)?
        } else {
            sqlx::query("SELECT * FROM bot_items ORDER BY updated_at DESC")
                .fetch_all(&self.pool)
                .await
                .map_err(map_err)?
        };
        rows.iter().map(row_to_bot_item).collect()
    }

    pub async fn get_bot_item(&self, id: &str) -> Result<Option<BotItem>> {
        let row = sqlx::query("SELECT * FROM bot_items WHERE id = ?1")
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .map_err(map_err)?;
        row.as_ref().map(row_to_bot_item).transpose()
    }

    pub async fn upsert_bot_item(&self, item: &BotItem) -> Result<()> {
        let choices_json = serde_json::to_string(&item.choices).unwrap_or_else(|_| "[]".into());
        sqlx::query(
            "INSERT INTO bot_items (
                id, bot_id, title, description, done_means, status, choices_json,
                snoozed_until, session_id, last_activity_at, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
             ON CONFLICT(id) DO UPDATE SET
                title = excluded.title,
                description = excluded.description,
                done_means = excluded.done_means,
                status = excluded.status,
                choices_json = excluded.choices_json,
                snoozed_until = excluded.snoozed_until,
                session_id = excluded.session_id,
                last_activity_at = excluded.last_activity_at,
                updated_at = excluded.updated_at",
        )
        .bind(&item.id)
        .bind(&item.bot_id)
        .bind(&item.title)
        .bind(&item.description)
        .bind(&item.done_means)
        .bind(item.status.as_str())
        .bind(choices_json)
        .bind(item.snoozed_until)
        .bind(&item.session_id)
        .bind(item.last_activity_at)
        .bind(item.created_at)
        .bind(item.updated_at)
        .execute(&self.pool)
        .await
        .map_err(map_err)?;
        Ok(())
    }

    pub async fn delete_bot_item(&self, id: &str) -> Result<()> {
        sqlx::query("DELETE FROM bot_items WHERE id = ?1")
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(map_err)?;
        Ok(())
    }

    // ==================== Bot Triggers ====================

    pub async fn list_bot_triggers(&self, bot_id: Option<&str>) -> Result<Vec<BotTrigger>> {
        let rows = if let Some(bid) = bot_id {
            sqlx::query("SELECT * FROM bot_triggers WHERE bot_id = ?1 ORDER BY created_at DESC")
                .bind(bid)
                .fetch_all(&self.pool)
                .await
                .map_err(map_err)?
        } else {
            sqlx::query("SELECT * FROM bot_triggers ORDER BY created_at DESC")
                .fetch_all(&self.pool)
                .await
                .map_err(map_err)?
        };
        rows.iter().map(row_to_bot_trigger).collect()
    }

    pub async fn get_bot_trigger(&self, id: &str) -> Result<Option<BotTrigger>> {
        let row = sqlx::query("SELECT * FROM bot_triggers WHERE id = ?1")
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .map_err(map_err)?;
        row.as_ref().map(row_to_bot_trigger).transpose()
    }

    pub async fn upsert_bot_trigger(&self, trigger: &BotTrigger) -> Result<()> {
        sqlx::query(
            "INSERT INTO bot_triggers (
                id, bot_id, kind, label, schedule_expr, prompt_template,
                target_workflow_id, webhook_token, enabled, last_fired_at,
                next_fire_at, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
             ON CONFLICT(id) DO UPDATE SET
                kind = excluded.kind,
                label = excluded.label,
                schedule_expr = excluded.schedule_expr,
                prompt_template = excluded.prompt_template,
                target_workflow_id = excluded.target_workflow_id,
                enabled = excluded.enabled,
                last_fired_at = excluded.last_fired_at,
                next_fire_at = excluded.next_fire_at",
        )
        .bind(&trigger.id)
        .bind(&trigger.bot_id)
        .bind(trigger.kind.as_str())
        .bind(&trigger.label)
        .bind(&trigger.schedule_expr)
        .bind(&trigger.prompt_template)
        .bind(&trigger.target_workflow_id)
        .bind(&trigger.webhook_token)
        .bind(i64::from(trigger.enabled))
        .bind(trigger.last_fired_at)
        .bind(trigger.next_fire_at)
        .bind(trigger.created_at)
        .execute(&self.pool)
        .await
        .map_err(map_err)?;
        Ok(())
    }

    pub async fn delete_bot_trigger(&self, id: &str) -> Result<()> {
        sqlx::query("DELETE FROM bot_triggers WHERE id = ?1")
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(map_err)?;
        Ok(())
    }

    // ==================== Bot Runs ====================

    pub async fn list_bot_runs(&self, bot_id: &str, limit: i64) -> Result<Vec<BotRun>> {
        let rows = sqlx::query(
            "SELECT * FROM bot_runs WHERE bot_id = ?1 ORDER BY started_at DESC LIMIT ?2",
        )
        .bind(bot_id)
        .bind(limit)
        .fetch_all(&self.pool)
        .await
        .map_err(map_err)?;
        rows.iter().map(row_to_bot_run).collect()
    }

    pub async fn upsert_bot_run(&self, run: &BotRun) -> Result<()> {
        sqlx::query(
            "INSERT INTO bot_runs (
                id, bot_id, trigger_id, item_id, session_id, workflow_run_id,
                status, summary, started_at, finished_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(id) DO UPDATE SET
                session_id = excluded.session_id,
                workflow_run_id = excluded.workflow_run_id,
                status = excluded.status,
                summary = excluded.summary,
                finished_at = excluded.finished_at",
        )
        .bind(&run.id)
        .bind(&run.bot_id)
        .bind(&run.trigger_id)
        .bind(&run.item_id)
        .bind(&run.session_id)
        .bind(&run.workflow_run_id)
        .bind(&run.status)
        .bind(&run.summary)
        .bind(run.started_at)
        .bind(run.finished_at)
        .execute(&self.pool)
        .await
        .map_err(map_err)?;
        Ok(())
    }

    // ==================== Workflows ====================

    pub async fn list_workflows(&self) -> Result<Vec<WorkflowDef>> {
        let rows = sqlx::query("SELECT * FROM workflows ORDER BY updated_at DESC")
            .fetch_all(&self.pool)
            .await
            .map_err(map_err)?;
        rows.iter().map(row_to_workflow).collect()
    }

    pub async fn get_workflow(&self, id: &str) -> Result<Option<WorkflowDef>> {
        let row = sqlx::query("SELECT * FROM workflows WHERE id = ?1")
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .map_err(map_err)?;
        row.as_ref().map(row_to_workflow).transpose()
    }

    pub async fn upsert_workflow(&self, wf: &WorkflowDef) -> Result<()> {
        let graph_json = serde_json::to_string(&wf.graph)
            .unwrap_or_else(|_| r#"{"nodes":[],"edges":[]}"#.into());
        sqlx::query(
            "INSERT INTO workflows (
                id, name, description, project_id, schema_version, graph_json, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                description = excluded.description,
                project_id = excluded.project_id,
                schema_version = excluded.schema_version,
                graph_json = excluded.graph_json,
                updated_at = excluded.updated_at",
        )
        .bind(&wf.id)
        .bind(&wf.name)
        .bind(&wf.description)
        .bind(&wf.project_id)
        .bind(wf.schema_version)
        .bind(graph_json)
        .bind(wf.created_at)
        .bind(wf.updated_at)
        .execute(&self.pool)
        .await
        .map_err(map_err)?;
        Ok(())
    }

    pub async fn delete_workflow(&self, id: &str) -> Result<()> {
        sqlx::query("DELETE FROM workflows WHERE id = ?1")
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(map_err)?;
        Ok(())
    }

    // ==================== Workflow Runs ====================

    pub async fn list_workflow_runs(
        &self,
        workflow_id: &str,
        limit: i64,
    ) -> Result<Vec<WorkflowRun>> {
        let rows = sqlx::query(
            "SELECT * FROM workflow_runs WHERE workflow_id = ?1 ORDER BY started_at DESC LIMIT ?2",
        )
        .bind(workflow_id)
        .bind(limit)
        .fetch_all(&self.pool)
        .await
        .map_err(map_err)?;
        rows.iter().map(row_to_workflow_run).collect()
    }

    pub async fn get_workflow_run(&self, id: &str) -> Result<Option<WorkflowRun>> {
        let row = sqlx::query("SELECT * FROM workflow_runs WHERE id = ?1")
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .map_err(map_err)?;
        row.as_ref().map(row_to_workflow_run).transpose()
    }

    pub async fn upsert_workflow_run(&self, run: &WorkflowRun) -> Result<()> {
        let inputs_json = serde_json::to_string(&run.inputs).unwrap_or_else(|_| "{}".into());
        let outputs_json = serde_json::to_string(&run.outputs).unwrap_or_else(|_| "{}".into());
        let states_json = serde_json::to_string(&run.node_states).unwrap_or_else(|_| "{}".into());
        sqlx::query(
            "INSERT INTO workflow_runs (
                id, workflow_id, status, inputs_json, outputs_json, node_states_json,
                error, started_at, finished_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(id) DO UPDATE SET
                status = excluded.status,
                outputs_json = excluded.outputs_json,
                node_states_json = excluded.node_states_json,
                error = excluded.error,
                finished_at = excluded.finished_at",
        )
        .bind(&run.id)
        .bind(&run.workflow_id)
        .bind(&run.status)
        .bind(inputs_json)
        .bind(outputs_json)
        .bind(states_json)
        .bind(&run.error)
        .bind(run.started_at)
        .bind(run.finished_at)
        .execute(&self.pool)
        .await
        .map_err(map_err)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gda_core::{NodePosition, WorkflowNode, WorkflowNodeKind, new_id, now_ms};

    #[tokio::test]
    async fn bots_and_workflows_sqlite_roundtrip() {
        let db = SqliteStore::open_in_memory().await.unwrap();
        let now = now_ms();

        let wf = WorkflowDef {
            id: new_id(),
            name: "Unity Build Check".into(),
            description: "Check C# scripts".into(),
            project_id: None,
            schema_version: 1,
            graph: WorkflowGraph {
                nodes: vec![WorkflowNode {
                    id: "n1".into(),
                    kind: WorkflowNodeKind::TextInput,
                    label: "输入".into(),
                    position: NodePosition { x: 0.0, y: 0.0 },
                    config: serde_json::json!({ "text": "hello" }),
                    max_retries: 0,
                }],
                edges: vec![],
            },
            created_at: now,
            updated_at: now,
        };
        db.upsert_workflow(&wf).await.unwrap();
        assert_eq!(db.list_workflows().await.unwrap().len(), 1);

        let bot = BotConfig {
            id: new_id(),
            name: "构建守护 Bot".into(),
            avatar: "守".into(),
            role_tag: "构建监控".into(),
            project_id: None,
            provider_id: None,
            model_id: None,
            permission_mode: PermissionMode::Ask,
            home_dir: ".test-bots/b1".into(),
            project_sync_enabled: false,
            enabled_skills: vec![],
            enabled_mcp: vec![],
            muted: false,
            enabled: true,
            created_at: now,
            updated_at: now,
        };
        db.upsert_bot(&bot).await.unwrap();
        assert_eq!(db.list_bots().await.unwrap().len(), 1);

        let item = BotItem {
            id: new_id(),
            bot_id: bot.id.clone(),
            title: "修复 Shader 编译警告".into(),
            description: "检查 URP Lit".into(),
            done_means: "零编译警告".into(),
            status: BotItemStatus::NeedsYou,
            choices: vec!["自动修复".into(), "忽略本次".into()],
            snoozed_until: None,
            session_id: None,
            last_activity_at: now,
            created_at: now,
            updated_at: now,
        };
        db.upsert_bot_item(&item).await.unwrap();
        let items = db.list_bot_items(Some(&bot.id)).await.unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].status, BotItemStatus::NeedsYou);
        assert_eq!(items[0].choices.len(), 2);

        let trigger = BotTrigger {
            id: new_id(),
            bot_id: bot.id.clone(),
            kind: BotTriggerKind::Cron,
            label: "每小时巡检".into(),
            schedule_expr: "*/60 * * * *".into(),
            prompt_template: "检查编译状态".into(),
            target_workflow_id: Some(wf.id.clone()),
            webhook_token: "tok_test".into(),
            enabled: true,
            last_fired_at: None,
            next_fire_at: Some(now + 60_000),
            created_at: now,
        };
        db.upsert_bot_trigger(&trigger).await.unwrap();
        assert_eq!(db.list_bot_triggers(Some(&bot.id)).await.unwrap().len(), 1);
    }
}
