-- GameDev Agent v1 initial SQLite schema

CREATE TABLE IF NOT EXISTS projects (
    id               TEXT PRIMARY KEY,
    name             TEXT NOT NULL,
    root_path        TEXT NOT NULL UNIQUE,
    engine_hint      TEXT NOT NULL DEFAULT 'generic',
    default_model_id TEXT,
    ignore_patterns  TEXT NOT NULL DEFAULT '[]',
    archived         INTEGER NOT NULL DEFAULT 0,
    created_at       INTEGER NOT NULL,
    updated_at       INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS sessions (
    id                  TEXT PRIMARY KEY,
    project_id          TEXT REFERENCES projects(id) ON DELETE SET NULL,
    parent_session_id   TEXT REFERENCES sessions(id) ON DELETE SET NULL,
    forked_from_msg_id  TEXT,
    title               TEXT NOT NULL,
    permission_mode     TEXT NOT NULL DEFAULT 'ask',
    provider_id         TEXT,
    model_id            TEXT,
    status              TEXT NOT NULL DEFAULT 'idle',
    archived            INTEGER NOT NULL DEFAULT 0,
    pinned              INTEGER NOT NULL DEFAULT 0,
    context_tokens_used INTEGER NOT NULL DEFAULT 0,
    context_tokens_max  INTEGER NOT NULL DEFAULT 128000,
    created_at          INTEGER NOT NULL,
    updated_at          INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS messages (
    id              TEXT PRIMARY KEY,
    session_id      TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    parent_msg_id   TEXT REFERENCES messages(id) ON DELETE SET NULL,
    role            TEXT NOT NULL,
    content_json    TEXT NOT NULL,
    reasoning_text  TEXT,
    usage_json      TEXT,
    is_compacted    INTEGER NOT NULL DEFAULT 0,
    created_at      INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS tool_executions (
    id              TEXT PRIMARY KEY,
    session_id      TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    message_id      TEXT NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
    tool_call_id    TEXT NOT NULL,
    source          TEXT NOT NULL,
    server_name     TEXT,
    tool_name       TEXT NOT NULL,
    arguments_json  TEXT NOT NULL,
    status          TEXT NOT NULL,
    result_text     TEXT,
    diff_patch      TEXT,
    started_at      INTEGER,
    finished_at     INTEGER
);

CREATE TABLE IF NOT EXISTS providers (
    id              TEXT PRIMARY KEY,
    name            TEXT NOT NULL,
    kind            TEXT NOT NULL,
    base_url        TEXT NOT NULL,
    api_key_ref     TEXT,
    extra_headers   TEXT NOT NULL DEFAULT '{}',
    enabled         INTEGER NOT NULL DEFAULT 1,
    is_builtin      INTEGER NOT NULL DEFAULT 0,
    created_at      INTEGER NOT NULL,
    updated_at      INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS models (
    id                  TEXT PRIMARY KEY,
    provider_id         TEXT NOT NULL REFERENCES providers(id) ON DELETE CASCADE,
    model_slug          TEXT NOT NULL,
    display_name        TEXT NOT NULL,
    api_mode            TEXT NOT NULL DEFAULT 'chat_completions',
    context_window      INTEGER NOT NULL DEFAULT 128000,
    max_output_tokens   INTEGER NOT NULL DEFAULT 8192,
    supports_vision     INTEGER NOT NULL DEFAULT 0,
    supports_tools      INTEGER NOT NULL DEFAULT 1,
    supports_reasoning  INTEGER NOT NULL DEFAULT 0,
    enabled             INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE IF NOT EXISTS mcp_servers (
    id              TEXT PRIMARY KEY,
    scope           TEXT NOT NULL,
    project_id      TEXT REFERENCES projects(id) ON DELETE CASCADE,
    name            TEXT NOT NULL,
    transport       TEXT NOT NULL,
    config_json     TEXT NOT NULL,
    preset_tag      TEXT,
    enabled         INTEGER NOT NULL DEFAULT 1,
    auto_approve    TEXT NOT NULL DEFAULT '[]',
    created_at      INTEGER NOT NULL,
    updated_at      INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS skill_states (
    skill_key       TEXT PRIMARY KEY,
    scope           TEXT NOT NULL,
    project_id      TEXT REFERENCES projects(id) ON DELETE CASCADE,
    enabled         INTEGER NOT NULL DEFAULT 1,
    pinned          INTEGER NOT NULL DEFAULT 0,
    updated_at      INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS app_settings (
    key             TEXT PRIMARY KEY,
    value_json      TEXT NOT NULL,
    updated_at      INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_sessions_project_updated ON sessions(project_id, archived, updated_at DESC);
CREATE INDEX IF NOT EXISTS idx_messages_session_created ON messages(session_id, created_at ASC);
CREATE INDEX IF NOT EXISTS idx_tools_session_msg ON tool_executions(session_id, message_id);
