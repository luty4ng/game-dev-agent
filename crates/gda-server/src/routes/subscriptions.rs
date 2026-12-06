//! Subscription login (OpenRouter PKCE OAuth, GitHub Copilot Device Flow) and
//! explicit local subscription credential import routes.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use gda_core::{GdaError, ProviderConfig, ProviderKind, mask_secret, new_id, now_ms};
use poem::http::StatusCode;
use poem::web::{Data, Json, Path};
use poem::{IntoResponse, Response, handler};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tracing::{info, warn};

use crate::state::{AppState, OAuthFlowRecord, error_response};

const GITHUB_COPILOT_CLIENT_ID: &str = "Iv1.b507a08c87ecfe98";
const OAUTH_FLOW_TIMEOUT_SECS: u64 = 300;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenRouterOAuthStartResponse {
    pub flow_id: String,
    pub auth_url: String,
    pub callback_url: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitHubDeviceStartResponse {
    pub flow_id: String,
    pub user_code: String,
    pub verification_uri: String,
    pub expires_in: u64,
    pub interval: u64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OAuthFlowStatusResponse {
    pub flow_id: String,
    pub kind: String,
    pub status: String,
    pub message: Option<String>,
    pub provider: Option<ProviderConfig>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DetectSubscriptionInput {
    pub service_id: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DetectSubscriptionResponse {
    pub detected: bool,
    pub source_label: Option<String>,
    pub masked_token: Option<String>,
    pub suggested_base_url: String,
    pub hint: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportSubscriptionInput {
    pub service_id: String,
    pub name: String,
    pub base_url: String,
    #[serde(default)]
    pub kind: ProviderKind,
    #[serde(default)]
    pub use_detected: bool,
    pub manual_token: Option<String>,
    #[serde(default)]
    pub extra_headers: BTreeMap<String, String>,
}

#[derive(Debug)]
struct DetectedCredential {
    source_label: String,
    token: String,
}

fn generate_pkce_pair() -> (String, String) {
    let mut bytes = [0u8; 32];
    rand::rng().fill_bytes(&mut bytes);
    let verifier = URL_SAFE_NO_PAD.encode(bytes);
    let digest = Sha256::digest(verifier.as_bytes());
    let challenge = URL_SAFE_NO_PAD.encode(digest);
    (verifier, challenge)
}

async fn save_subscription_provider(
    state: &AppState,
    name: &str,
    kind: ProviderKind,
    base_url: &str,
    secret_token: &str,
    extra_headers: BTreeMap<String, String>,
) -> gda_core::Result<ProviderConfig> {
    let id = new_id();
    let ref_id = format!("provider:{id}");
    state.secrets.set_secret(&ref_id, secret_token.trim())?;

    let now = now_ms();
    let mut provider = ProviderConfig {
        id,
        name: name.trim().to_owned(),
        kind,
        base_url: base_url.trim().trim_end_matches('/').to_owned(),
        api_key_ref: Some(ref_id),
        api_key_masked: Some(mask_secret(secret_token.trim())),
        has_api_key: true,
        extra_headers,
        enabled: true,
        is_builtin: false,
        created_at: now,
        updated_at: now,
    };

    state.db.upsert_provider(&provider).await?;
    provider.has_api_key = true;
    provider.api_key_masked = Some(mask_secret(secret_token.trim()));
    Ok(provider)
}

fn parse_query_param(request_line: &str, target_key: &str) -> Option<String> {
    let path_and_query = request_line.split_whitespace().nth(1)?;
    let query = path_and_query.split_once('?')?.1;
    url::form_urlencoded::parse(query.as_bytes())
        .find(|(k, _)| k == target_key)
        .map(|(_, v)| v.into_owned())
}

fn html_response(status: &str, title: &str, body_text: &str) -> Vec<u8> {
    let html = format!(
        "<!doctype html><html lang=\"zh-CN\"><head><meta charset=\"utf-8\"><title>{title}</title>\
        <style>body{{font-family:-apple-system,BlinkMacSystemFont,'Segoe UI',sans-serif;background:#111111;color:#f4f4f5;\
        display:flex;align-items:center;justify-content:center;min-height:100vh;margin:0;}}\
        .card{{background:#1b1b1e;border:1px solid #2e2e32;border-radius:12px;padding:28px 32px;max-width:440px;text-align:center;}}\
        h1{{font-size:18px;margin:0 0 10px;}}p{{font-size:14px;color:#a1a1aa;margin:0;line-height:1.6;}}</style></head>\
        <body><div class=\"card\"><h1>{title}</h1><p>{body_text}</p></div></body></html>"
    );
    format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{html}",
        html.len()
    )
    .into_bytes()
}

/// Starts an OpenRouter PKCE OAuth authorization flow with a local one-shot loopback callback.
#[handler]
pub async fn start_openrouter_oauth(Data(state): Data<&AppState>) -> Response {
    let listener = match TcpListener::bind("127.0.0.1:0").await {
        Ok(l) => l,
        Err(err) => {
            return error_response(GdaError::Internal(format!("无法监听本地回调端口: {err}")));
        }
    };

    let local_port = match listener.local_addr() {
        Ok(addr) => addr.port(),
        Err(err) => {
            return error_response(GdaError::Internal(format!("无法解析本地回调端口: {err}")));
        }
    };

    let flow_id = new_id();
    let (code_verifier, code_challenge) = generate_pkce_pair();
    let callback_url = format!("http://127.0.0.1:{local_port}/callback");
    let encoded_callback: String =
        url::form_urlencoded::byte_serialize(callback_url.as_bytes()).collect();
    let auth_url = format!(
        "https://openrouter.ai/auth?callback_url={encoded_callback}&code_challenge={code_challenge}&code_challenge_method=S256"
    );

    state.oauth_flows.insert(
        flow_id.clone(),
        OAuthFlowRecord {
            kind: "openrouter_oauth".to_owned(),
            status: "pending".to_owned(),
            message: Some("等待浏览器完成 OpenRouter 授权...".to_owned()),
            provider: None,
            device_code: None,
            created_at: now_ms(),
        },
    );

    let bg_state = state.clone();
    let bg_flow_id = flow_id.clone();
    tokio::spawn(async move {
        let accepted = tokio::time::timeout(
            Duration::from_secs(OAUTH_FLOW_TIMEOUT_SECS),
            listener.accept(),
        )
        .await;

        let Ok(Ok((mut socket, _))) = accepted else {
            if let Some(mut rec) = bg_state.oauth_flows.get_mut(&bg_flow_id) {
                rec.status = "expired".to_owned();
                rec.message = Some("授权等待超时，请重新发起连接。".to_owned());
            }
            return;
        };

        let mut buf = [0u8; 4096];
        let n = socket.read(&mut buf).await.unwrap_or(0);
        let req_text = String::from_utf8_lossy(&buf[..n]);
        let first_line = req_text.lines().next().unwrap_or_default();
        let Some(code) = parse_query_param(first_line, "code") else {
            let _ = socket
                .write_all(&html_response(
                    "400 Bad Request",
                    "授权未完成",
                    "未检测到有效授权码，请关闭此页面并在 GameDev Agent 中重试。",
                ))
                .await;
            if let Some(mut rec) = bg_state.oauth_flows.get_mut(&bg_flow_id) {
                rec.status = "error".to_owned();
                rec.message = Some("回调中未包含授权码。".to_owned());
            }
            return;
        };

        let http = reqwest::Client::new();
        let exchange = http
            .post("https://openrouter.ai/api/v1/auth/keys")
            .json(&serde_json::json!({
                "code": code,
                "code_verifier": code_verifier,
                "code_challenge_method": "S256"
            }))
            .send()
            .await;

        match exchange {
            Ok(resp) if resp.status().is_success() => {
                let parsed: serde_json::Value = resp.json().await.unwrap_or_default();
                if let Some(api_key) = parsed
                    .get("key")
                    .and_then(serde_json::Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    let mut headers = BTreeMap::new();
                    headers.insert("X-Title".to_owned(), "GameDev Agent".to_owned());
                    match save_subscription_provider(
                        &bg_state,
                        "OpenRouter（授权登录）",
                        ProviderKind::OpenaiCompatible,
                        "https://openrouter.ai/api/v1",
                        api_key,
                        headers,
                    )
                    .await
                    {
                        Ok(provider) => {
                            info!(provider_id = %provider.id, "OpenRouter OAuth provider connected");
                            let _ = socket
                                .write_all(&html_response(
                                    "200 OK",
                                    "OpenRouter 授权成功",
                                    "密钥已安全存入 Windows 凭据管理器。现在可以关闭此页面并返回 GameDev Agent。",
                                ))
                                .await;
                            if let Some(mut rec) = bg_state.oauth_flows.get_mut(&bg_flow_id) {
                                rec.status = "completed".to_owned();
                                rec.message =
                                    Some("已完成 OpenRouter 授权并安全保存密钥。".to_owned());
                                rec.provider = Some(provider);
                            }
                        }
                        Err(err) => {
                            warn!(error = %err, "failed saving OpenRouter OAuth provider");
                            let _ = socket
                                .write_all(&html_response(
                                    "500 Internal Server Error",
                                    "保存密钥失败",
                                    "授权成功，但本地保存时发生错误，请返回应用查看提示。",
                                ))
                                .await;
                            if let Some(mut rec) = bg_state.oauth_flows.get_mut(&bg_flow_id) {
                                rec.status = "error".to_owned();
                                rec.message = Some(format!("保存服务配置失败: {err}"));
                            }
                        }
                    }
                } else {
                    let _ = socket
                        .write_all(&html_response(
                            "502 Bad Gateway",
                            "授权换取失败",
                            "OpenRouter 未返回有效密钥，请重试。",
                        ))
                        .await;
                    if let Some(mut rec) = bg_state.oauth_flows.get_mut(&bg_flow_id) {
                        rec.status = "error".to_owned();
                        rec.message = Some("OpenRouter 未返回有效密钥。".to_owned());
                    }
                }
            }
            Ok(resp) => {
                let status_code = resp.status();
                let _ = socket
                    .write_all(&html_response(
                        "502 Bad Gateway",
                        "授权换取失败",
                        "无法向 OpenRouter 换取访问密钥，请返回应用重试。",
                    ))
                    .await;
                if let Some(mut rec) = bg_state.oauth_flows.get_mut(&bg_flow_id) {
                    rec.status = "error".to_owned();
                    rec.message = Some(format!("OpenRouter 换取密钥失败（HTTP {status_code}）。"));
                }
            }
            Err(err) => {
                let _ = socket
                    .write_all(&html_response(
                        "502 Bad Gateway",
                        "网络请求失败",
                        "无法连接 OpenRouter 服务，请检查网络或代理设置后重试。",
                    ))
                    .await;
                if let Some(mut rec) = bg_state.oauth_flows.get_mut(&bg_flow_id) {
                    rec.status = "error".to_owned();
                    rec.message = Some(format!("请求 OpenRouter 失败: {err}"));
                }
            }
        }
    });

    Json(OpenRouterOAuthStartResponse {
        flow_id,
        auth_url,
        callback_url,
    })
    .into_response()
}

/// Starts a GitHub Copilot OAuth Device Code authorization flow.
#[handler]
pub async fn start_github_device_flow(Data(state): Data<&AppState>) -> Response {
    let client = reqwest::Client::new();
    let form_body = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("client_id", GITHUB_COPILOT_CLIENT_ID)
        .append_pair("scope", "read:user")
        .finish();
    let resp = match client
        .post("https://github.com/login/device/code")
        .header("Accept", "application/json")
        .header("Content-Type", "application/x-www-form-urlencoded")
        .body(form_body)
        .send()
        .await
    {
        Ok(r) => r,
        Err(err) => {
            return error_response(GdaError::Llm(format!(
                "无法连接 GitHub 授权服务，请检查网络或代理: {err}"
            )));
        }
    };

    if !resp.status().is_success() {
        return error_response(GdaError::Llm(format!(
            "GitHub 设备授权初始化失败（HTTP {}）",
            resp.status()
        )));
    }

    let body: serde_json::Value = match resp.json().await {
        Ok(v) => v,
        Err(err) => {
            return error_response(GdaError::Llm(format!("解析 GitHub 授权响应失败: {err}")));
        }
    };

    let Some(device_code) = body.get("device_code").and_then(serde_json::Value::as_str) else {
        return error_response(GdaError::Llm("GitHub 未返回 device_code".to_owned()));
    };
    let Some(user_code) = body.get("user_code").and_then(serde_json::Value::as_str) else {
        return error_response(GdaError::Llm("GitHub 未返回用户验证码".to_owned()));
    };
    let verification_uri = body
        .get("verification_uri")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("https://github.com/login/device")
        .to_owned();
    let expires_in = body
        .get("expires_in")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(900);
    let interval = body
        .get("interval")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(5);

    let flow_id = new_id();
    state.oauth_flows.insert(
        flow_id.clone(),
        OAuthFlowRecord {
            kind: "github_copilot".to_owned(),
            status: "pending".to_owned(),
            message: Some("请在浏览器中输入验证码并确认授权。".to_owned()),
            provider: None,
            device_code: Some(device_code.to_owned()),
            created_at: now_ms(),
        },
    );

    Json(GitHubDeviceStartResponse {
        flow_id,
        user_code: user_code.to_owned(),
        verification_uri,
        expires_in,
        interval,
    })
    .into_response()
}

/// Polls GitHub's device flow token endpoint for a previously initiated flow.
#[handler]
pub async fn poll_github_device_flow(
    Data(state): Data<&AppState>,
    Path(flow_id): Path<String>,
) -> Response {
    let record = match state.oauth_flows.get(&flow_id) {
        Some(r) => r.clone(),
        None => {
            return error_response(GdaError::NotFound("授权会话不存在或已过期".to_owned()));
        }
    };

    if record.status == "completed" {
        return Json(OAuthFlowStatusResponse {
            flow_id,
            kind: record.kind,
            status: record.status,
            message: record.message,
            provider: record.provider,
        })
        .into_response();
    }

    let Some(device_code) = record.device_code.as_deref() else {
        return error_response(GdaError::InvalidInput(
            "无效的 GitHub 设备授权状态".to_owned(),
        ));
    };

    let client = reqwest::Client::new();
    let form_body = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("client_id", GITHUB_COPILOT_CLIENT_ID)
        .append_pair("device_code", device_code)
        .append_pair("grant_type", "urn:ietf:params:oauth:grant-type:device_code")
        .finish();
    let resp = match client
        .post("https://github.com/login/oauth/access_token")
        .header("Accept", "application/json")
        .header("Content-Type", "application/x-www-form-urlencoded")
        .body(form_body)
        .send()
        .await
    {
        Ok(r) => r,
        Err(err) => {
            return error_response(GdaError::Llm(format!("轮询 GitHub 授权失败: {err}")));
        }
    };

    let body: serde_json::Value = resp.json().await.unwrap_or_default();
    if let Some(access_token) = body
        .get("access_token")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let mut headers = BTreeMap::new();
        headers.insert("Editor-Version".to_owned(), "GameDevAgent/0.1.0".to_owned());
        headers.insert(
            "Copilot-Integration-Id".to_owned(),
            "vscode-chat".to_owned(),
        );
        match save_subscription_provider(
            state,
            "GitHub Copilot（订阅）",
            ProviderKind::OpenaiCompatible,
            "https://api.githubcopilot.com",
            access_token,
            headers,
        )
        .await
        {
            Ok(provider) => {
                if let Some(mut rec) = state.oauth_flows.get_mut(&flow_id) {
                    rec.status = "completed".to_owned();
                    rec.message = Some("GitHub Copilot 订阅已连接并安全保存。".to_owned());
                    rec.provider = Some(provider.clone());
                    rec.device_code = None;
                }
                return Json(OAuthFlowStatusResponse {
                    flow_id,
                    kind: "github_copilot".to_owned(),
                    status: "completed".to_owned(),
                    message: Some("GitHub Copilot 订阅已连接并安全保存。".to_owned()),
                    provider: Some(provider),
                })
                .into_response();
            }
            Err(err) => return error_response(err),
        }
    }

    let err_code = body
        .get("error")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("authorization_pending");

    let (status, msg) = match err_code {
        "authorization_pending" => ("pending", "等待你在浏览器中完成授权确认..."),
        "slow_down" => ("pending", "等待授权确认中（已降低轮询频率）..."),
        "expired_token" => ("expired", "验证码已过期，请重新发起 GitHub Copilot 登录。"),
        "access_denied" => ("error", "你已取消本次 GitHub 授权。"),
        other => ("error", other),
    };

    if let Some(mut rec) = state.oauth_flows.get_mut(&flow_id) {
        rec.status = status.to_owned();
        rec.message = Some(msg.to_owned());
    }

    Json(OAuthFlowStatusResponse {
        flow_id,
        kind: "github_copilot".to_owned(),
        status: status.to_owned(),
        message: Some(msg.to_owned()),
        provider: None,
    })
    .into_response()
}

/// Returns the current status of an active OAuth flow.
#[handler]
pub async fn get_oauth_flow_status(
    Data(state): Data<&AppState>,
    Path(flow_id): Path<String>,
) -> Response {
    match state.oauth_flows.get(&flow_id) {
        Some(rec) => Json(OAuthFlowStatusResponse {
            flow_id,
            kind: rec.kind.clone(),
            status: rec.status.clone(),
            message: rec.message.clone(),
            provider: rec.provider.clone(),
        })
        .into_response(),
        None => error_response(GdaError::NotFound("授权会话不存在".to_owned())),
    }
}

fn home_dir() -> Option<PathBuf> {
    directories::BaseDirs::new().map(|b| b.home_dir().to_path_buf())
}

fn extract_json_string(val: &serde_json::Value, path: &[&str]) -> Option<String> {
    let mut cur = val;
    for seg in path {
        cur = cur.get(*seg)?;
    }
    cur.as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

fn extract_credential_from_json(service_id: &str, json: &serde_json::Value) -> Option<String> {
    match service_id {
        "anthropic_sub" => extract_json_string(json, &["claudeAiOauth", "accessToken"])
            .or_else(|| extract_json_string(json, &["oauthToken"]))
            .or_else(|| extract_json_string(json, &["access_token"]))
            .or_else(|| extract_json_string(json, &["apiKey"])),
        "openai_sub" | "openai_chatgpt_plus" => {
            extract_json_string(json, &["tokens", "access_token"])
                .or_else(|| extract_json_string(json, &["OPENAI_API_KEY"]))
                .or_else(|| extract_json_string(json, &["access_token"]))
        }
        "github_copilot" => json.as_object().and_then(|map| {
            map.values().find_map(|entry| {
                extract_json_string(entry, &["oauth_token"])
                    .or_else(|| extract_json_string(entry, &["token"]))
            })
        }),
        "kimi_sub" => extract_json_string(json, &["access_token"])
            .or_else(|| extract_json_string(json, &["api_key"]))
            .or_else(|| extract_json_string(json, &["token"])),
        _ => extract_json_string(json, &["access_token"])
            .or_else(|| extract_json_string(json, &["token"]))
            .or_else(|| extract_json_string(json, &["api_key"])),
    }
}

fn candidate_credential_paths(service_id: &str) -> Vec<(String, PathBuf)> {
    let Some(home) = home_dir() else {
        return Vec::new();
    };
    let mut paths = Vec::new();
    match service_id {
        "anthropic_sub" => {
            paths.push((
                "本机 Claude Code 订阅凭证".to_owned(),
                home.join(".claude").join(".credentials.json"),
            ));
        }
        "openai_sub" | "openai_chatgpt_plus" => {
            paths.push((
                "本机 Codex / ChatGPT 订阅凭证".to_owned(),
                home.join(".codex").join("auth.json"),
            ));
        }
        "github_copilot" => {
            if let Some(base) = directories::BaseDirs::new() {
                paths.push((
                    "本机 GitHub Copilot 凭证".to_owned(),
                    base.data_local_dir()
                        .join("github-copilot")
                        .join("hosts.json"),
                ));
                paths.push((
                    "本机 GitHub Copilot 凭证".to_owned(),
                    base.config_dir().join("github-copilot").join("hosts.json"),
                ));
            }
            paths.push((
                "本机 GitHub Copilot 凭证".to_owned(),
                home.join(".config")
                    .join("github-copilot")
                    .join("hosts.json"),
            ));
        }
        "kimi_sub" => {
            paths.push((
                "本机 Kimi Code 订阅凭证".to_owned(),
                home.join(".kimi").join("credentials.json"),
            ));
            paths.push((
                "本机 Kimi Code 配置".to_owned(),
                home.join(".kimi").join("config.json"),
            ));
        }
        _ => {}
    }
    paths
}

fn detect_credential_for_service(service_id: &str) -> Option<DetectedCredential> {
    for (label, path) in candidate_credential_paths(service_id) {
        if !path.is_file() {
            continue;
        }
        let Ok(raw) = std::fs::read_to_string(&path) else {
            continue;
        };
        let Ok(json) = serde_json::from_str::<serde_json::Value>(&raw) else {
            continue;
        };
        if let Some(token) = extract_credential_from_json(service_id, &json) {
            return Some(DetectedCredential {
                source_label: label,
                token,
            });
        }
    }
    None
}

fn suggested_endpoint_for_subscription(service_id: &str) -> (&'static str, &'static str) {
    match service_id {
        "anthropic_sub" => (
            "https://api.anthropic.com/v1",
            "若本机已登录 Claude Code 可直接导入；也可粘贴你的 Anthropic 订阅令牌或中转接口地址。",
        ),
        "openai_sub" | "openai_chatgpt_plus" => (
            "https://api.openai.com/v1",
            "若本机已登录 Codex CLI / ChatGPT 订阅可直接导入；也可粘贴订阅令牌或兼容接口地址。",
        ),
        "github_copilot" => (
            "https://api.githubcopilot.com",
            "推荐使用上方 GitHub 设备码一键授权，或导入本机已登录的 GitHub Copilot 订阅凭证。",
        ),
        "kimi_sub" => (
            "https://api.kimi.com/coding/v1",
            "支持导入本机 Kimi Code 订阅凭证，或粘贴你的 Kimi Code 编程订阅令牌。",
        ),
        "meta_muse_sub" => (
            "https://api.llama.com/compat/v1",
            "请输入你的 Meta（Muse 订阅）访问令牌与兼容接口地址，密钥将加密保存在 Windows 凭据管理器中。",
        ),
        "xai_sub" => (
            "https://api.x.ai/v1",
            "请输入你的 SuperGrok / X Premium 对应的 xAI 访问令牌。",
        ),
        "radius_sub" => (
            "https://api.radius.ai/v1",
            "请输入你的 Radius 订阅访问令牌与服务地址。",
        ),
        "openrouter_oauth" => (
            "https://openrouter.ai/api/v1",
            "点击按钮即可打开浏览器完成 OpenRouter 官方授权，自动安全写入本地凭据管理器。",
        ),
        _ => (
            "https://api.openai.com/v1",
            "请输入该订阅服务的访问令牌与兼容接口地址。",
        ),
    }
}

/// Checks if a local CLI subscription credential exists for the selected service (explicit user action only).
#[handler]
pub async fn detect_local_subscription(Json(input): Json<DetectSubscriptionInput>) -> Response {
    let (suggested_base_url, hint) = suggested_endpoint_for_subscription(&input.service_id);
    if let Some(found) = detect_credential_for_service(&input.service_id) {
        return Json(DetectSubscriptionResponse {
            detected: true,
            source_label: Some(found.source_label),
            masked_token: Some(mask_secret(&found.token)),
            suggested_base_url: suggested_base_url.to_owned(),
            hint: hint.to_owned(),
        })
        .into_response();
    }

    Json(DetectSubscriptionResponse {
        detected: false,
        source_label: None,
        masked_token: None,
        suggested_base_url: suggested_base_url.to_owned(),
        hint: hint.to_owned(),
    })
    .into_response()
}

/// Imports a detected local subscription credential or manually supplied subscription token into Keyring + SQLite.
#[handler]
pub async fn import_subscription(
    Data(state): Data<&AppState>,
    Json(input): Json<ImportSubscriptionInput>,
) -> Response {
    if input.name.trim().is_empty() || input.base_url.trim().is_empty() {
        return error_response(GdaError::InvalidInput(
            "服务名称与接口地址不能为空".to_owned(),
        ));
    }

    let token = if input.use_detected {
        match detect_credential_for_service(&input.service_id) {
            Some(found) => found.token,
            None => {
                return error_response(GdaError::NotFound(
                    "未在本机检测到可用的订阅凭证，请改用手动粘贴令牌或浏览器授权。".to_owned(),
                ));
            }
        }
    } else {
        match input
            .manual_token
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(t) => t.to_owned(),
            None => {
                return error_response(GdaError::InvalidInput(
                    "请填写订阅令牌或访问密钥".to_owned(),
                ));
            }
        }
    };

    match save_subscription_provider(
        state,
        &input.name,
        input.kind,
        &input.base_url,
        &token,
        input.extra_headers,
    )
    .await
    {
        Ok(provider) => (StatusCode::CREATED, Json(provider)).into_response(),
        Err(err) => error_response(err),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_pair_generates_valid_base64url_strings() {
        let (verifier, challenge) = generate_pkce_pair();
        assert!(verifier.len() >= 40);
        assert_eq!(challenge.len(), 43);
        assert!(!challenge.contains('='));
        assert!(!challenge.contains('+'));
        assert!(!challenge.contains('/'));
    }

    #[test]
    fn credential_extractors_parse_known_cli_formats() {
        let claude = serde_json::json!({
            "claudeAiOauth": { "accessToken": "sk-ant-oat01-testtoken123456" }
        });
        assert_eq!(
            extract_credential_from_json("anthropic_sub", &claude).as_deref(),
            Some("sk-ant-oat01-testtoken123456")
        );

        let codex = serde_json::json!({
            "tokens": { "access_token": "eyJhbGciOiJSUzI1NiJ9.codex" }
        });
        assert_eq!(
            extract_credential_from_json("openai_sub", &codex).as_deref(),
            Some("eyJhbGciOiJSUzI1NiJ9.codex")
        );

        let copilot = serde_json::json!({
            "github.com": { "oauth_token": "ghu_exampletoken9999" }
        });
        assert_eq!(
            extract_credential_from_json("github_copilot", &copilot).as_deref(),
            Some("ghu_exampletoken9999")
        );
    }

    #[test]
    fn query_param_parser_extracts_oauth_code() {
        let line = "GET /callback?code=abc_12345&state=ok HTTP/1.1";
        assert_eq!(
            parse_query_param(line, "code").as_deref(),
            Some("abc_12345")
        );
        assert_eq!(parse_query_param(line, "missing"), None);
    }
}
