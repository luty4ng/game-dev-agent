//! SQLite persistent source-of-truth repository using `sqlx` in WAL mode.

use std::collections::BTreeMap;
use std::path::Path;
use std::str::FromStr;

use gda_core::{
    ApiMode, AppSettings, ContentBlock, EngineHint, GdaError, McpScope, McpServerConfig,
    McpTransport, Message, MessageRole, ModelEntry, PermissionMode, Project, ProviderConfig,
    ProviderKind, Result, Session, SessionStatus, SkillScope, TokenUsage, ToolExecStatus,
    ToolExecution, ToolSource, new_id, now_ms,
};
use serde_json::Value;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::{Row, SqlitePool};
use tracing::info;

/// Persistent storage backed by SQLite.
#[derive(Clone)]
pub struct SqliteStore {
    pub(crate) pool: SqlitePool,
}

impl SqliteStore {
    /// Opens or creates a SQLite database at `db_path`, configures WAL mode, runs migrations,
    /// and seeds default built-in BYOK providers on first launch.
    ///
    /// # Errors
    /// Returns [`GdaError::Storage`] if opening the DB or executing migrations fails.
    pub async fn open(db_path: &Path) -> Result<Self> {
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| GdaError::Storage(format!("creating db directory: {e}")))?;
        }

        let opts = SqliteConnectOptions::new()
            .filename(db_path)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Normal)
            .foreign_keys(true)
            .busy_timeout(std::time::Duration::from_secs(5));

        let pool = SqlitePoolOptions::new()
            .max_connections(8)
            .connect_with(opts)
            .await
            .map_err(|e| GdaError::Storage(format!("connecting sqlite: {e}")))?;

        let store = Self { pool };
        store.run_migrations().await?;
        info!(path = %db_path.display(), "SQLite store initialized (WAL mode)");
        Ok(store)
    }

    /// Opens an in-memory SQLite database for automated testing.
    ///
    /// # Errors
    /// Returns [`GdaError::Storage`] if initialization fails.
    pub async fn open_in_memory() -> Result<Self> {
        let opts = SqliteConnectOptions::from_str("sqlite::memory:")
            .map_err(|e| GdaError::Storage(e.to_string()))?
            .foreign_keys(true);

        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(opts)
            .await
            .map_err(|e| GdaError::Storage(e.to_string()))?;

        let store = Self { pool };
        store.run_migrations().await?;
        Ok(store)
    }

    async fn run_migrations(&self) -> Result<()> {
        sqlx::migrate!("./migrations")
            .run(&self.pool)
            .await
            .map_err(|e| GdaError::Storage(format!("running migrations: {e}")))?;
        Ok(())
    }

    /// Executes a lightweight `SELECT 1` liveness probe.
    pub async fn ping(&self) -> Result<()> {
        let _: i64 = sqlx::query_scalar("SELECT 1")
            .fetch_one(&self.pool)
            .await
            .map_err(map_db_err)?;
        Ok(())
    }

    // ==================== Settings ====================

    /// Loads global application settings, returning defaults if not yet persisted.
    pub async fn load_settings(&self) -> Result<AppSettings> {
        let row = sqlx::query("SELECT value_json FROM app_settings WHERE key = 'global'")
            .fetch_optional(&self.pool)
            .await
            .map_err(map_db_err)?;

        let Some(row) = row else {
            return Ok(AppSettings::default());
        };
        let raw: String = row.try_get("value_json").map_err(map_db_err)?;
        serde_json::from_str(&raw)
            .map_err(|e| GdaError::Storage(format!("parsing app_settings: {e}")))
    }

    /// Persists global application settings.
    pub async fn save_settings(&self, settings: &AppSettings) -> Result<()> {
        let raw = serde_json::to_string(settings)
            .map_err(|e| GdaError::Storage(format!("serializing app_settings: {e}")))?;
        let now = now_ms();
        sqlx::query(
            "INSERT INTO app_settings (key, value_json, updated_at) VALUES ('global', ?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json, updated_at = excluded.updated_at",
        )
        .bind(raw)
        .bind(now)
        .execute(&self.pool)
        .await
        .map_err(map_db_err)?;
        Ok(())
    }

    // ==================== Projects ====================

    pub async fn list_projects(&self, include_archived: bool) -> Result<Vec<Project>> {
        let sql = if include_archived {
            "SELECT * FROM projects ORDER BY archived ASC, updated_at DESC"
        } else {
            "SELECT * FROM projects WHERE archived = 0 ORDER BY updated_at DESC"
        };
        let rows = sqlx::query(sql)
            .fetch_all(&self.pool)
            .await
            .map_err(map_db_err)?;
        rows.iter().map(row_to_project).collect()
    }

    pub async fn get_project(&self, id: &str) -> Result<Option<Project>> {
        let row = sqlx::query("SELECT * FROM projects WHERE id = ?1")
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .map_err(map_db_err)?;
        row.as_ref().map(row_to_project).transpose()
    }

    pub async fn find_project_by_path(&self, root_path: &str) -> Result<Option<Project>> {
        let row = sqlx::query("SELECT * FROM projects WHERE root_path = ?1")
            .bind(root_path)
            .fetch_optional(&self.pool)
            .await
            .map_err(map_db_err)?;
        row.as_ref().map(row_to_project).transpose()
    }

    pub async fn upsert_project(&self, project: &Project) -> Result<()> {
        let ignore_json = serde_json::to_string(&project.ignore_patterns)
            .map_err(|e| GdaError::Storage(e.to_string()))?;
        sqlx::query(
            "INSERT INTO projects (id, name, root_path, engine_hint, default_model_id, ignore_patterns, archived, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(id) DO UPDATE SET
               name = excluded.name,
               root_path = excluded.root_path,
               engine_hint = excluded.engine_hint,
               default_model_id = excluded.default_model_id,
               ignore_patterns = excluded.ignore_patterns,
               archived = excluded.archived,
               updated_at = excluded.updated_at",
        )
        .bind(&project.id)
        .bind(&project.name)
        .bind(&project.root_path)
        .bind(project.engine_hint.as_str())
        .bind(&project.default_model_id)
        .bind(ignore_json)
        .bind(i64::from(project.archived))
        .bind(project.created_at)
        .bind(project.updated_at)
        .execute(&self.pool)
        .await
        .map_err(map_db_err)?;
        Ok(())
    }

    pub async fn delete_project(&self, id: &str) -> Result<()> {
        sqlx::query("DELETE FROM projects WHERE id = ?1")
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(map_db_err)?;
        Ok(())
    }

    // ==================== Sessions ====================

    pub async fn list_sessions(
        &self,
        project_id: Option<&str>,
        include_archived: bool,
        query: Option<&str>,
    ) -> Result<Vec<Session>> {
        let mut rows = if let Some(pid) = project_id {
            sqlx::query(
                "SELECT * FROM sessions WHERE project_id = ?1 AND (?2 = 1 OR archived = 0)
                 ORDER BY pinned DESC, updated_at DESC",
            )
            .bind(pid)
            .bind(i64::from(include_archived))
            .fetch_all(&self.pool)
            .await
            .map_err(map_db_err)?
        } else {
            sqlx::query(
                "SELECT * FROM sessions WHERE (?1 = 1 OR archived = 0)
                 ORDER BY pinned DESC, updated_at DESC",
            )
            .bind(i64::from(include_archived))
            .fetch_all(&self.pool)
            .await
            .map_err(map_db_err)?
        };

        let mut sessions: Vec<Session> = rows.iter().map(row_to_session).collect::<Result<_>>()?;
        if let Some(q) = query.map(str::trim).filter(|s| !s.is_empty()) {
            let needle = q.to_ascii_lowercase();
            // Also match sessions whose messages contain the search query
            let matching_msg_sessions: Vec<String> = sqlx::query_scalar(
                "SELECT DISTINCT session_id FROM messages WHERE lower(content_json) LIKE ?1",
            )
            .bind(format!("%{needle}%"))
            .fetch_all(&self.pool)
            .await
            .map_err(map_db_err)?;

            sessions.retain(|s| {
                s.title.to_ascii_lowercase().contains(&needle)
                    || matching_msg_sessions.contains(&s.id)
            });
        }
        rows.clear();
        Ok(sessions)
    }

    pub async fn get_session(&self, id: &str) -> Result<Option<Session>> {
        let row = sqlx::query("SELECT * FROM sessions WHERE id = ?1")
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .map_err(map_db_err)?;
        row.as_ref().map(row_to_session).transpose()
    }

    pub async fn upsert_session(&self, session: &Session) -> Result<()> {
        sqlx::query(
            "INSERT INTO sessions (id, project_id, parent_session_id, forked_from_msg_id, title, permission_mode, provider_id, model_id, status, archived, pinned, context_tokens_used, context_tokens_max, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)
             ON CONFLICT(id) DO UPDATE SET
               project_id = excluded.project_id,
               title = excluded.title,
               permission_mode = excluded.permission_mode,
               provider_id = excluded.provider_id,
               model_id = excluded.model_id,
               status = excluded.status,
               archived = excluded.archived,
               pinned = excluded.pinned,
               context_tokens_used = excluded.context_tokens_used,
               context_tokens_max = excluded.context_tokens_max,
               updated_at = excluded.updated_at",
        )
        .bind(&session.id)
        .bind(&session.project_id)
        .bind(&session.parent_session_id)
        .bind(&session.forked_from_msg_id)
        .bind(&session.title)
        .bind(session.permission_mode.as_str())
        .bind(&session.provider_id)
        .bind(&session.model_id)
        .bind(session.status.as_str())
        .bind(i64::from(session.archived))
        .bind(i64::from(session.pinned))
        .bind(session.context_tokens_used)
        .bind(session.context_tokens_max)
        .bind(session.created_at)
        .bind(session.updated_at)
        .execute(&self.pool)
        .await
        .map_err(map_db_err)?;
        Ok(())
    }

    pub async fn update_session_status(
        &self,
        session_id: &str,
        status: SessionStatus,
    ) -> Result<()> {
        sqlx::query("UPDATE sessions SET status = ?1, updated_at = ?2 WHERE id = ?3")
            .bind(status.as_str())
            .bind(now_ms())
            .bind(session_id)
            .execute(&self.pool)
            .await
            .map_err(map_db_err)?;
        Ok(())
    }

    pub async fn update_session_context(
        &self,
        session_id: &str,
        used_tokens: i64,
        max_tokens: i64,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE sessions SET context_tokens_used = ?1, context_tokens_max = ?2, updated_at = ?3 WHERE id = ?4",
        )
        .bind(used_tokens)
        .bind(max_tokens)
        .bind(now_ms())
        .bind(session_id)
        .execute(&self.pool)
        .await
        .map_err(map_db_err)?;
        Ok(())
    }

    pub async fn delete_session(&self, id: &str) -> Result<()> {
        sqlx::query("DELETE FROM sessions WHERE id = ?1")
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(map_db_err)?;
        Ok(())
    }

    pub async fn delete_sessions_batch(&self, ids: &[String]) -> Result<usize> {
        let mut deleted = 0usize;
        for id in ids {
            let res = sqlx::query("DELETE FROM sessions WHERE id = ?1")
                .bind(id)
                .execute(&self.pool)
                .await
                .map_err(map_db_err)?;
            deleted += usize::try_from(res.rows_affected()).unwrap_or(0);
        }
        Ok(deleted)
    }

    /// Forks a session from a specific message (or all messages if `from_msg_id` is `None`).
    pub async fn branch_session(
        &self,
        source_session_id: &str,
        from_msg_id: Option<&str>,
        title_override: Option<String>,
    ) -> Result<Session> {
        let source = self
            .get_session(source_session_id)
            .await?
            .ok_or_else(|| GdaError::NotFound(format!("session {source_session_id}")))?;
        let messages = self.list_messages(source_session_id).await?;

        let now = now_ms();
        let new_session = Session {
            id: new_id(),
            project_id: source.project_id.clone(),
            parent_session_id: Some(source.id.clone()),
            forked_from_msg_id: from_msg_id.map(str::to_owned),
            title: title_override.unwrap_or_else(|| format!("{} (Branch)", source.title)),
            permission_mode: source.permission_mode,
            provider_id: source.provider_id.clone(),
            model_id: source.model_id.clone(),
            status: SessionStatus::Idle,
            archived: false,
            pinned: false,
            context_tokens_used: source.context_tokens_used,
            context_tokens_max: source.context_tokens_max,
            created_at: now,
            updated_at: now,
        };
        self.upsert_session(&new_session).await?;

        let mut prev_new_id: Option<String> = None;
        for msg in messages {
            let cloned_id = new_id();
            let cloned = Message {
                id: cloned_id.clone(),
                session_id: new_session.id.clone(),
                parent_msg_id: prev_new_id.clone(),
                role: msg.role,
                content: msg.content,
                reasoning_text: msg.reasoning_text,
                usage: msg.usage,
                is_compacted: msg.is_compacted,
                created_at: msg.created_at,
            };
            self.insert_message(&cloned).await?;
            prev_new_id = Some(cloned_id);

            if let Some(target_id) = from_msg_id
                && msg.id == target_id
            {
                break;
            }
        }

        Ok(new_session)
    }

    // ==================== Messages & Tool Executions ====================

    pub async fn list_messages(&self, session_id: &str) -> Result<Vec<Message>> {
        let rows = sqlx::query(
            "SELECT * FROM messages WHERE session_id = ?1 ORDER BY created_at ASC, rowid ASC",
        )
        .bind(session_id)
        .fetch_all(&self.pool)
        .await
        .map_err(map_db_err)?;
        rows.iter().map(row_to_message).collect()
    }

    pub async fn insert_message(&self, msg: &Message) -> Result<()> {
        let content_json =
            serde_json::to_string(&msg.content).map_err(|e| GdaError::Storage(e.to_string()))?;
        let usage_json = msg
            .usage
            .as_ref()
            .map(serde_json::to_string)
            .transpose()
            .map_err(|e| GdaError::Storage(e.to_string()))?;

        sqlx::query(
            "INSERT INTO messages (id, session_id, parent_msg_id, role, content_json, reasoning_text, usage_json, is_compacted, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        )
        .bind(&msg.id)
        .bind(&msg.session_id)
        .bind(&msg.parent_msg_id)
        .bind(msg.role.as_str())
        .bind(content_json)
        .bind(&msg.reasoning_text)
        .bind(usage_json)
        .bind(i64::from(msg.is_compacted))
        .bind(msg.created_at)
        .execute(&self.pool)
        .await
        .map_err(map_db_err)?;
        Ok(())
    }

    pub async fn update_message_content(
        &self,
        msg_id: &str,
        content: &[ContentBlock],
        reasoning_text: Option<&str>,
        usage: Option<&TokenUsage>,
    ) -> Result<()> {
        let content_json =
            serde_json::to_string(content).map_err(|e| GdaError::Storage(e.to_string()))?;
        let usage_json = usage
            .map(serde_json::to_string)
            .transpose()
            .map_err(|e| GdaError::Storage(e.to_string()))?;

        sqlx::query(
            "UPDATE messages SET content_json = ?1, reasoning_text = ?2, usage_json = ?3 WHERE id = ?4",
        )
        .bind(content_json)
        .bind(reasoning_text)
        .bind(usage_json)
        .bind(msg_id)
        .execute(&self.pool)
        .await
        .map_err(map_db_err)?;
        Ok(())
    }

    pub async fn mark_messages_compacted(&self, msg_ids: &[String]) -> Result<()> {
        for id in msg_ids {
            sqlx::query("UPDATE messages SET is_compacted = 1 WHERE id = ?1")
                .bind(id)
                .execute(&self.pool)
                .await
                .map_err(map_db_err)?;
        }
        Ok(())
    }

    pub async fn upsert_tool_execution(&self, exec: &ToolExecution) -> Result<()> {
        sqlx::query(
            "INSERT INTO tool_executions (id, session_id, message_id, tool_call_id, source, server_name, tool_name, arguments_json, status, result_text, diff_patch, started_at, finished_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
             ON CONFLICT(id) DO UPDATE SET
               status = excluded.status,
               result_text = excluded.result_text,
               diff_patch = excluded.diff_patch,
               started_at = excluded.started_at,
               finished_at = excluded.finished_at",
        )
        .bind(&exec.id)
        .bind(&exec.session_id)
        .bind(&exec.message_id)
        .bind(&exec.tool_call_id)
        .bind(exec.source.as_str())
        .bind(&exec.server_name)
        .bind(&exec.tool_name)
        .bind(&exec.arguments_json)
        .bind(exec.status.as_str())
        .bind(&exec.result_text)
        .bind(&exec.diff_patch)
        .bind(exec.started_at)
        .bind(exec.finished_at)
        .execute(&self.pool)
        .await
        .map_err(map_db_err)?;
        Ok(())
    }

    pub async fn list_tool_executions(&self, session_id: &str) -> Result<Vec<ToolExecution>> {
        let rows = sqlx::query(
            "SELECT * FROM tool_executions WHERE session_id = ?1 ORDER BY started_at ASC, rowid ASC",
        )
        .bind(session_id)
        .fetch_all(&self.pool)
        .await
        .map_err(map_db_err)?;
        rows.iter().map(row_to_tool_exec).collect()
    }

    // ==================== Providers & Models ====================

    pub async fn list_providers(&self) -> Result<Vec<ProviderConfig>> {
        let rows = sqlx::query("SELECT * FROM providers ORDER BY is_builtin DESC, created_at ASC")
            .fetch_all(&self.pool)
            .await
            .map_err(map_db_err)?;
        rows.iter().map(row_to_provider).collect()
    }

    pub async fn get_provider(&self, id: &str) -> Result<Option<ProviderConfig>> {
        let row = sqlx::query("SELECT * FROM providers WHERE id = ?1")
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .map_err(map_db_err)?;
        row.as_ref().map(row_to_provider).transpose()
    }

    pub async fn upsert_provider(&self, provider: &ProviderConfig) -> Result<()> {
        let headers_json = serde_json::to_string(&provider.extra_headers)
            .map_err(|e| GdaError::Storage(e.to_string()))?;
        sqlx::query(
            "INSERT INTO providers (id, name, kind, base_url, api_key_ref, extra_headers, enabled, is_builtin, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(id) DO UPDATE SET
               name = excluded.name,
               kind = excluded.kind,
               base_url = excluded.base_url,
               api_key_ref = excluded.api_key_ref,
               extra_headers = excluded.extra_headers,
               enabled = excluded.enabled,
               updated_at = excluded.updated_at",
        )
        .bind(&provider.id)
        .bind(&provider.name)
        .bind(provider.kind.as_str())
        .bind(&provider.base_url)
        .bind(&provider.api_key_ref)
        .bind(headers_json)
        .bind(i64::from(provider.enabled))
        .bind(i64::from(provider.is_builtin))
        .bind(provider.created_at)
        .bind(provider.updated_at)
        .execute(&self.pool)
        .await
        .map_err(map_db_err)?;
        Ok(())
    }

    pub async fn delete_provider(&self, id: &str) -> Result<()> {
        sqlx::query("DELETE FROM providers WHERE id = ?1")
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(map_db_err)?;
        Ok(())
    }

    pub async fn list_models(&self, provider_id: Option<&str>) -> Result<Vec<ModelEntry>> {
        let rows = if let Some(pid) = provider_id {
            sqlx::query("SELECT * FROM models WHERE provider_id = ?1 ORDER BY display_name ASC")
                .bind(pid)
                .fetch_all(&self.pool)
                .await
                .map_err(map_db_err)?
        } else {
            sqlx::query("SELECT * FROM models ORDER BY provider_id ASC, display_name ASC")
                .fetch_all(&self.pool)
                .await
                .map_err(map_db_err)?
        };
        rows.iter().map(row_to_model).collect()
    }

    pub async fn get_model(&self, id: &str) -> Result<Option<ModelEntry>> {
        let row = sqlx::query("SELECT * FROM models WHERE id = ?1")
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .map_err(map_db_err)?;
        row.as_ref().map(row_to_model).transpose()
    }

    pub async fn upsert_model(&self, model: &ModelEntry) -> Result<()> {
        sqlx::query(
            "INSERT INTO models (id, provider_id, model_slug, display_name, api_mode, context_window, max_output_tokens, supports_vision, supports_tools, supports_reasoning, enabled)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT(id) DO UPDATE SET
               model_slug = excluded.model_slug,
               display_name = excluded.display_name,
               api_mode = excluded.api_mode,
               context_window = excluded.context_window,
               max_output_tokens = excluded.max_output_tokens,
               supports_vision = excluded.supports_vision,
               supports_tools = excluded.supports_tools,
               supports_reasoning = excluded.supports_reasoning,
               enabled = excluded.enabled",
        )
        .bind(&model.id)
        .bind(&model.provider_id)
        .bind(&model.model_slug)
        .bind(&model.display_name)
        .bind(model.api_mode.as_str())
        .bind(model.context_window)
        .bind(model.max_output_tokens)
        .bind(i64::from(model.supports_vision))
        .bind(i64::from(model.supports_tools))
        .bind(i64::from(model.supports_reasoning))
        .bind(i64::from(model.enabled))
        .execute(&self.pool)
        .await
        .map_err(map_db_err)?;
        Ok(())
    }

    pub async fn delete_model(&self, id: &str) -> Result<()> {
        sqlx::query("DELETE FROM models WHERE id = ?1")
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(map_db_err)?;
        Ok(())
    }

    // ==================== MCP Servers ====================

    pub async fn list_mcp_servers(&self, project_id: Option<&str>) -> Result<Vec<McpServerConfig>> {
        let rows = if let Some(pid) = project_id {
            sqlx::query(
                "SELECT * FROM mcp_servers WHERE scope = 'global' OR project_id = ?1 ORDER BY scope ASC, name ASC",
            )
            .bind(pid)
            .fetch_all(&self.pool)
            .await
            .map_err(map_db_err)?
        } else {
            sqlx::query("SELECT * FROM mcp_servers ORDER BY scope ASC, name ASC")
                .fetch_all(&self.pool)
                .await
                .map_err(map_db_err)?
        };
        rows.iter().map(row_to_mcp).collect()
    }

    pub async fn get_mcp_server(&self, id: &str) -> Result<Option<McpServerConfig>> {
        let row = sqlx::query("SELECT * FROM mcp_servers WHERE id = ?1")
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .map_err(map_db_err)?;
        row.as_ref().map(row_to_mcp).transpose()
    }

    pub async fn upsert_mcp_server(&self, srv: &McpServerConfig) -> Result<()> {
        let cfg_str = serde_json::to_string(&srv.config_json)
            .map_err(|e| GdaError::Storage(e.to_string()))?;
        let auto_str = serde_json::to_string(&srv.auto_approve)
            .map_err(|e| GdaError::Storage(e.to_string()))?;
        sqlx::query(
            "INSERT INTO mcp_servers (id, scope, project_id, name, transport, config_json, preset_tag, enabled, auto_approve, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT(id) DO UPDATE SET
               scope = excluded.scope,
               project_id = excluded.project_id,
               name = excluded.name,
               transport = excluded.transport,
               config_json = excluded.config_json,
               preset_tag = excluded.preset_tag,
               enabled = excluded.enabled,
               auto_approve = excluded.auto_approve,
               updated_at = excluded.updated_at",
        )
        .bind(&srv.id)
        .bind(srv.scope.as_str())
        .bind(&srv.project_id)
        .bind(&srv.name)
        .bind(srv.transport.as_str())
        .bind(cfg_str)
        .bind(&srv.preset_tag)
        .bind(i64::from(srv.enabled))
        .bind(auto_str)
        .bind(srv.created_at)
        .bind(srv.updated_at)
        .execute(&self.pool)
        .await
        .map_err(map_db_err)?;
        Ok(())
    }

    pub async fn delete_mcp_server(&self, id: &str) -> Result<()> {
        sqlx::query("DELETE FROM mcp_servers WHERE id = ?1")
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(map_db_err)?;
        Ok(())
    }

    // ==================== Skill States ====================

    pub async fn list_skill_states(&self) -> Result<BTreeMap<String, (bool, bool)>> {
        let rows = sqlx::query("SELECT skill_key, enabled, pinned FROM skill_states")
            .fetch_all(&self.pool)
            .await
            .map_err(map_db_err)?;
        let mut map = BTreeMap::new();
        for row in rows {
            let key: String = row.try_get("skill_key").map_err(map_db_err)?;
            let enabled: i64 = row.try_get("enabled").map_err(map_db_err)?;
            let pinned: i64 = row.try_get("pinned").map_err(map_db_err)?;
            map.insert(key, (enabled != 0, pinned != 0));
        }
        Ok(map)
    }

    pub async fn set_skill_state(
        &self,
        skill_key: &str,
        scope: SkillScope,
        project_id: Option<&str>,
        enabled: bool,
        pinned: bool,
    ) -> Result<()> {
        sqlx::query(
            "INSERT INTO skill_states (skill_key, scope, project_id, enabled, pinned, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(skill_key) DO UPDATE SET
               enabled = excluded.enabled,
               pinned = excluded.pinned,
               updated_at = excluded.updated_at",
        )
        .bind(skill_key)
        .bind(scope.as_str())
        .bind(project_id)
        .bind(i64::from(enabled))
        .bind(i64::from(pinned))
        .bind(now_ms())
        .execute(&self.pool)
        .await
        .map_err(map_db_err)?;
        Ok(())
    }
}

fn map_db_err(err: sqlx::Error) -> GdaError {
    GdaError::Storage(err.to_string())
}

fn row_to_project(row: &sqlx::sqlite::SqliteRow) -> Result<Project> {
    let ignore_raw: String = row.try_get("ignore_patterns").map_err(map_db_err)?;
    let ignore_patterns: Vec<String> = serde_json::from_str(&ignore_raw).unwrap_or_default();
    Ok(Project {
        id: row.try_get("id").map_err(map_db_err)?,
        name: row.try_get("name").map_err(map_db_err)?,
        root_path: row.try_get("root_path").map_err(map_db_err)?,
        engine_hint: EngineHint::from_db(
            row.try_get::<String, _>("engine_hint")
                .map_err(map_db_err)?
                .as_str(),
        ),
        default_model_id: row.try_get("default_model_id").map_err(map_db_err)?,
        ignore_patterns,
        archived: row.try_get::<i64, _>("archived").map_err(map_db_err)? != 0,
        created_at: row.try_get("created_at").map_err(map_db_err)?,
        updated_at: row.try_get("updated_at").map_err(map_db_err)?,
    })
}

fn row_to_session(row: &sqlx::sqlite::SqliteRow) -> Result<Session> {
    Ok(Session {
        id: row.try_get("id").map_err(map_db_err)?,
        project_id: row.try_get("project_id").map_err(map_db_err)?,
        parent_session_id: row.try_get("parent_session_id").map_err(map_db_err)?,
        forked_from_msg_id: row.try_get("forked_from_msg_id").map_err(map_db_err)?,
        title: row.try_get("title").map_err(map_db_err)?,
        permission_mode: PermissionMode::from_db(
            row.try_get::<String, _>("permission_mode")
                .map_err(map_db_err)?
                .as_str(),
        ),
        provider_id: row.try_get("provider_id").map_err(map_db_err)?,
        model_id: row.try_get("model_id").map_err(map_db_err)?,
        status: SessionStatus::from_db(
            row.try_get::<String, _>("status")
                .map_err(map_db_err)?
                .as_str(),
        ),
        archived: row.try_get::<i64, _>("archived").map_err(map_db_err)? != 0,
        pinned: row.try_get::<i64, _>("pinned").map_err(map_db_err)? != 0,
        context_tokens_used: row.try_get("context_tokens_used").map_err(map_db_err)?,
        context_tokens_max: row.try_get("context_tokens_max").map_err(map_db_err)?,
        created_at: row.try_get("created_at").map_err(map_db_err)?,
        updated_at: row.try_get("updated_at").map_err(map_db_err)?,
    })
}

fn row_to_message(row: &sqlx::sqlite::SqliteRow) -> Result<Message> {
    let content_raw: String = row.try_get("content_json").map_err(map_db_err)?;
    let content: Vec<ContentBlock> = serde_json::from_str(&content_raw).unwrap_or_default();
    let usage_raw: Option<String> = row.try_get("usage_json").map_err(map_db_err)?;
    let usage: Option<TokenUsage> = usage_raw
        .as_deref()
        .and_then(|s| serde_json::from_str(s).ok());
    Ok(Message {
        id: row.try_get("id").map_err(map_db_err)?,
        session_id: row.try_get("session_id").map_err(map_db_err)?,
        parent_msg_id: row.try_get("parent_msg_id").map_err(map_db_err)?,
        role: MessageRole::from_db(
            row.try_get::<String, _>("role")
                .map_err(map_db_err)?
                .as_str(),
        ),
        content,
        reasoning_text: row.try_get("reasoning_text").map_err(map_db_err)?,
        usage,
        is_compacted: row.try_get::<i64, _>("is_compacted").map_err(map_db_err)? != 0,
        created_at: row.try_get("created_at").map_err(map_db_err)?,
    })
}

fn row_to_tool_exec(row: &sqlx::sqlite::SqliteRow) -> Result<ToolExecution> {
    Ok(ToolExecution {
        id: row.try_get("id").map_err(map_db_err)?,
        session_id: row.try_get("session_id").map_err(map_db_err)?,
        message_id: row.try_get("message_id").map_err(map_db_err)?,
        tool_call_id: row.try_get("tool_call_id").map_err(map_db_err)?,
        source: ToolSource::from_db(
            row.try_get::<String, _>("source")
                .map_err(map_db_err)?
                .as_str(),
        ),
        server_name: row.try_get("server_name").map_err(map_db_err)?,
        tool_name: row.try_get("tool_name").map_err(map_db_err)?,
        arguments_json: row.try_get("arguments_json").map_err(map_db_err)?,
        status: ToolExecStatus::from_db(
            row.try_get::<String, _>("status")
                .map_err(map_db_err)?
                .as_str(),
        ),
        result_text: row.try_get("result_text").map_err(map_db_err)?,
        diff_patch: row.try_get("diff_patch").map_err(map_db_err)?,
        started_at: row.try_get("started_at").map_err(map_db_err)?,
        finished_at: row.try_get("finished_at").map_err(map_db_err)?,
    })
}

fn row_to_provider(row: &sqlx::sqlite::SqliteRow) -> Result<ProviderConfig> {
    let headers_raw: String = row.try_get("extra_headers").map_err(map_db_err)?;
    let extra_headers: BTreeMap<String, String> =
        serde_json::from_str(&headers_raw).unwrap_or_default();
    Ok(ProviderConfig {
        id: row.try_get("id").map_err(map_db_err)?,
        name: row.try_get("name").map_err(map_db_err)?,
        kind: ProviderKind::from_db(
            row.try_get::<String, _>("kind")
                .map_err(map_db_err)?
                .as_str(),
        ),
        base_url: row.try_get("base_url").map_err(map_db_err)?,
        api_key_ref: row.try_get("api_key_ref").map_err(map_db_err)?,
        api_key_masked: None,
        has_api_key: false,
        extra_headers,
        enabled: row.try_get::<i64, _>("enabled").map_err(map_db_err)? != 0,
        is_builtin: row.try_get::<i64, _>("is_builtin").map_err(map_db_err)? != 0,
        created_at: row.try_get("created_at").map_err(map_db_err)?,
        updated_at: row.try_get("updated_at").map_err(map_db_err)?,
    })
}

fn row_to_model(row: &sqlx::sqlite::SqliteRow) -> Result<ModelEntry> {
    Ok(ModelEntry {
        id: row.try_get("id").map_err(map_db_err)?,
        provider_id: row.try_get("provider_id").map_err(map_db_err)?,
        model_slug: row.try_get("model_slug").map_err(map_db_err)?,
        display_name: row.try_get("display_name").map_err(map_db_err)?,
        api_mode: ApiMode::from_db(
            row.try_get::<String, _>("api_mode")
                .map_err(map_db_err)?
                .as_str(),
        ),
        context_window: row.try_get("context_window").map_err(map_db_err)?,
        max_output_tokens: row.try_get("max_output_tokens").map_err(map_db_err)?,
        supports_vision: row
            .try_get::<i64, _>("supports_vision")
            .map_err(map_db_err)?
            != 0,
        supports_tools: row
            .try_get::<i64, _>("supports_tools")
            .map_err(map_db_err)?
            != 0,
        supports_reasoning: row
            .try_get::<i64, _>("supports_reasoning")
            .map_err(map_db_err)?
            != 0,
        enabled: row.try_get::<i64, _>("enabled").map_err(map_db_err)? != 0,
    })
}

fn row_to_mcp(row: &sqlx::sqlite::SqliteRow) -> Result<McpServerConfig> {
    let cfg_raw: String = row.try_get("config_json").map_err(map_db_err)?;
    let config_json: Value =
        serde_json::from_str(&cfg_raw).unwrap_or(Value::Object(Default::default()));
    let auto_raw: String = row.try_get("auto_approve").map_err(map_db_err)?;
    let auto_approve: Vec<String> = serde_json::from_str(&auto_raw).unwrap_or_default();
    Ok(McpServerConfig {
        id: row.try_get("id").map_err(map_db_err)?,
        scope: McpScope::from_db(
            row.try_get::<String, _>("scope")
                .map_err(map_db_err)?
                .as_str(),
        ),
        project_id: row.try_get("project_id").map_err(map_db_err)?,
        name: row.try_get("name").map_err(map_db_err)?,
        transport: McpTransport::from_db(
            row.try_get::<String, _>("transport")
                .map_err(map_db_err)?
                .as_str(),
        ),
        config_json,
        preset_tag: row.try_get("preset_tag").map_err(map_db_err)?,
        enabled: row.try_get::<i64, _>("enabled").map_err(map_db_err)? != 0,
        auto_approve,
        created_at: row.try_get("created_at").map_err(map_db_err)?,
        updated_at: row.try_get("updated_at").map_err(map_db_err)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn sqlite_starts_clean_and_branches_sessions() {
        let store = SqliteStore::open_in_memory().await.unwrap();
        let providers = store.list_providers().await.unwrap();
        assert!(providers.is_empty());

        let now = now_ms();
        let session = Session {
            id: new_id(),
            project_id: None,
            parent_session_id: None,
            forked_from_msg_id: None,
            title: "Unity Shader Debug".to_owned(),
            permission_mode: PermissionMode::Ask,
            provider_id: Some("openai".to_owned()),
            model_id: Some("openai:gpt-4.1".to_owned()),
            status: SessionStatus::Idle,
            archived: false,
            pinned: false,
            context_tokens_used: 0,
            context_tokens_max: 128_000,
            created_at: now,
            updated_at: now,
        };
        store.upsert_session(&session).await.unwrap();

        let m1 = Message {
            id: new_id(),
            session_id: session.id.clone(),
            parent_msg_id: None,
            role: MessageRole::User,
            content: vec![ContentBlock::Text {
                text: "Check URP lit shader".to_owned(),
            }],
            reasoning_text: None,
            usage: None,
            is_compacted: false,
            created_at: now,
        };
        let m2 = Message {
            id: new_id(),
            session_id: session.id.clone(),
            parent_msg_id: Some(m1.id.clone()),
            role: MessageRole::Assistant,
            content: vec![ContentBlock::Text {
                text: "Sure, let's inspect it.".to_owned(),
            }],
            reasoning_text: None,
            usage: None,
            is_compacted: false,
            created_at: now + 1,
        };
        store.insert_message(&m1).await.unwrap();
        store.insert_message(&m2).await.unwrap();

        let forked = store
            .branch_session(&session.id, Some(&m1.id), None)
            .await
            .unwrap();
        assert_eq!(
            forked.parent_session_id.as_deref(),
            Some(session.id.as_str())
        );
        let forked_msgs = store.list_messages(&forked.id).await.unwrap();
        assert_eq!(forked_msgs.len(), 1);
    }
}
