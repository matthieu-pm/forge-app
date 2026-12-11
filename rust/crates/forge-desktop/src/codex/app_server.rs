//! The Codex `app-server` JSON-RPC adapter, ported from
//! `model-broker/adapters/codex-app-server.ts`. Turns run read-only, approvals
//! go to the user, and only Forge's read tools are offered to the model.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{Map, Value, json};

use super::chatgpt::{ChatGptPlan, RuntimeModel};
use super::process::{JsonLineProcess, Listener, ProcessOptions, Unsubscribe};

#[derive(Clone, Debug, PartialEq)]
pub struct RuntimeAccount {
    pub email: Option<String>,
    pub plan_type: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RuntimeSnapshot {
    pub account: Option<RuntimeAccount>,
    pub models: Vec<RuntimeModel>,
}

fn invalid(what: &str) -> String {
    format!("The local runtime returned an invalid {what}.")
}

fn forge_dynamic_tools() -> Value {
    json!([{
        "type": "namespace",
        "name": "forge",
        "description": "Read authorized data from the current Forge workspace.",
        "tools": [
            {
                "type": "function",
                "name": "teams_list",
                "description": "List teams in the current Forge workspace.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "cursor": { "type": "string" },
                        "limit": { "type": "integer", "minimum": 1, "maximum": 100 },
                    },
                    "additionalProperties": false,
                },
            },
            {
                "type": "function",
                "name": "teams_get",
                "description": "Get one team by id or slug.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "id": { "type": "string", "format": "uuid" },
                        "slug": { "type": "string" },
                    },
                    "additionalProperties": false,
                },
            },
            {
                "type": "function",
                "name": "workspace_describe",
                "description": "Describe the current Forge workspace.",
                "inputSchema": { "type": "object", "additionalProperties": false },
            },
        ],
    }])
}

/// Arguments that route the app-server to the ChatGPT plan with the token
/// passed in `ACCESS_TOKEN`, without storing responses.
fn plan_arguments() -> Vec<String> {
    [
        "app-server",
        "--listen",
        "stdio://",
        "-c",
        "model_provider=\"openai_chatgpt_plan\"",
        "-c",
        "model_providers.openai_chatgpt_plan.name=\"ChatGPT plan\"",
        "-c",
        "model_providers.openai_chatgpt_plan.base_url=\"https://api.openai.com/v1\"",
        "-c",
        "model_providers.openai_chatgpt_plan.env_key=\"ACCESS_TOKEN\"",
        "-c",
        "model_providers.openai_chatgpt_plan.wire_api=\"responses\"",
        "-c",
        "model_providers.openai_chatgpt_plan.requires_openai_auth=false",
        "-c",
        "model_providers.openai_chatgpt_plan.supports_websockets=false",
        "-c",
        "disable_response_storage=true",
    ]
    .into_iter()
    .map(str::to_string)
    .collect()
}

fn non_empty_string(value: Option<&Value>) -> Option<String> {
    value
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

/// `{ <key>: { id: <non-empty string> } }` from thread and turn responses.
fn nested_id(response: &Value, key: &str) -> Result<String, String> {
    non_empty_string(response.get(key).and_then(|value| value.get("id")))
        .ok_or_else(|| invalid(key))
}

fn optional_string(object: &Map<String, Value>, key: &str) -> Result<Option<String>, String> {
    match object.get(key) {
        None => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(invalid(key)),
    }
}

/// One `model/list` page: each model with its `hidden` flag, and the next cursor.
type ModelPage = (Vec<(RuntimeModel, bool)>, Option<String>);

/// `modelListSchema` for one page.
fn parse_model_page(page: &Value) -> Result<ModelPage, String> {
    let page = page.as_object().ok_or_else(|| invalid("model list"))?;
    let models = match page.get("data") {
        None => Vec::new(),
        Some(Value::Array(data)) => data
            .iter()
            .map(|model| {
                let model = model.as_object().ok_or_else(|| invalid("model"))?;
                let id = non_empty_string(model.get("id")).ok_or_else(|| invalid("model"))?;
                let efforts = match model.get("supportedReasoningEfforts") {
                    None => Vec::new(),
                    Some(Value::Array(options)) => options
                        .iter()
                        .map(|option| match option {
                            Value::String(effort) => Ok(effort.clone()),
                            Value::Object(option) => option
                                .get("reasoningEffort")
                                .and_then(Value::as_str)
                                .map(str::to_string)
                                .ok_or_else(|| invalid("model")),
                            _ => Err(invalid("model")),
                        })
                        .collect::<Result<_, _>>()?,
                    Some(_) => return Err(invalid("model")),
                };
                let context = match model.get("contextWindow") {
                    None => None,
                    Some(Value::Number(number))
                        if number.as_f64().is_some_and(|n| n > 0.0 && n.fract() == 0.0) =>
                    {
                        Some(number.clone())
                    }
                    Some(_) => return Err(invalid("model")),
                };
                let hidden = match model.get("hidden") {
                    None => false,
                    Some(Value::Bool(hidden)) => *hidden,
                    Some(_) => return Err(invalid("model")),
                };
                Ok((
                    RuntimeModel {
                        display_name: optional_string(model, "displayName")?
                            .unwrap_or_else(|| id.clone()),
                        id,
                        supported_reasoning_efforts: efforts,
                        context_window_tokens: context,
                    },
                    hidden,
                ))
            })
            .collect::<Result<_, String>>()?,
        Some(_) => return Err(invalid("model list")),
    };
    let cursor = match page.get("nextCursor") {
        None | Some(Value::Null) => None,
        Some(Value::String(cursor)) => Some(cursor.clone()),
        Some(_) => return Err(invalid("model list")),
    };
    Ok((models, cursor))
}

/// `loginResponseSchema`: browser or device-code login metadata only.
fn parse_login(response: &Value) -> Result<Value, String> {
    let field = |key: &str| non_empty_string(response.get(key));
    let is_url = |value: &str| url::Url::parse(value).is_ok();
    match response.get("type").and_then(Value::as_str) {
        Some("chatgpt") => match (field("loginId"), field("authUrl")) {
            (Some(login_id), Some(auth_url)) if is_url(&auth_url) => Ok(json!({
                "type": "chatgpt", "loginId": login_id, "authUrl": auth_url,
            })),
            _ => Err(invalid("login response")),
        },
        Some("chatgptDeviceCode") => {
            match (
                field("loginId"),
                field("verificationUrl"),
                field("userCode"),
            ) {
                (Some(login_id), Some(url), Some(code)) if is_url(&url) => Ok(json!({
                    "type": "chatgptDeviceCode", "loginId": login_id,
                    "verificationUrl": url, "userCode": code,
                })),
                _ => Err(invalid("login response")),
            }
        }
        _ => Err(invalid("login response")),
    }
}

pub struct CodexAppServer {
    process: JsonLineProcess,
    cwd: PathBuf,
    chatgpt: Option<Arc<dyn ChatGptPlan>>,
    /// The process generation that completed `initialize`.
    initialized: tokio::sync::Mutex<Option<u64>>,
}

impl CodexAppServer {
    pub fn new(
        executable_path: &Path,
        cwd: &Path,
        chatgpt: Option<Arc<dyn ChatGptPlan>>,
        options: ProcessOptions,
    ) -> Self {
        let (arguments, process_cwd) = match chatgpt {
            Some(_) => (plan_arguments(), cwd.join("chatgpt-codex")),
            None => (
                ["app-server", "--listen", "stdio://"]
                    .map(str::to_string)
                    .to_vec(),
                cwd.to_path_buf(),
            ),
        };
        Self {
            process: JsonLineProcess::new(
                executable_path.to_path_buf(),
                arguments,
                process_cwd,
                options,
            ),
            cwd: cwd.to_path_buf(),
            chatgpt,
            initialized: tokio::sync::Mutex::new(None),
        }
    }

    pub fn process(&self) -> &JsonLineProcess {
        &self.process
    }

    /// Initializes each new app-server process once. A changed plan token
    /// restarts the process; a crashed one is re-initialized after its restart.
    pub async fn initialize(&self) -> Result<(), String> {
        let mut initialized = self.initialized.lock().await;
        if let Some(chatgpt) = &self.chatgpt {
            use std::os::unix::fs::DirBuilderExt;
            std::fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(self.cwd.join("chatgpt-codex"))
                .map_err(|error| error.to_string())?;
            if self
                .process
                .set_chatgpt_token(&chatgpt.access_token().await?)
            {
                *initialized = None;
            }
        }
        self.process.start()?;
        let generation = self.process.generation();
        if *initialized == Some(generation) {
            return Ok(());
        }
        self.process
            .request(
                "initialize",
                json!({
                    "clientInfo": {
                        "name": if self.chatgpt.is_some() { "Forge" } else { "forge" },
                        "title": "Forge",
                        "version": "0.1.0",
                    },
                    "capabilities": { "experimentalApi": true, "optOutNotificationMethods": [] },
                }),
            )
            .await?;
        self.process.notify("initialized", json!({}));
        *initialized = Some(generation);
        Ok(())
    }

    pub async fn snapshot(&self) -> Result<RuntimeSnapshot, String> {
        if let Some(chatgpt) = &self.chatgpt {
            return match chatgpt.profile().await? {
                Some(profile) if profile.plan_enabled => Ok(RuntimeSnapshot {
                    account: Some(RuntimeAccount {
                        email: profile.email,
                        plan_type: Some("ChatGPT plan".into()),
                    }),
                    models: chatgpt.models().await?,
                }),
                _ => Ok(RuntimeSnapshot {
                    account: None,
                    models: Vec::new(),
                }),
            };
        }
        self.initialize().await?;
        let response = self
            .process
            .request("account/read", json!({ "refreshToken": false }))
            .await?;
        let response = response.as_object().ok_or_else(|| invalid("account"))?;
        let account = match response.get("account") {
            Some(Value::Null) => None,
            Some(Value::Object(account)) => {
                optional_string(account, "type")?;
                Some(RuntimeAccount {
                    email: optional_string(account, "email")?,
                    plan_type: optional_string(account, "planType")?,
                })
            }
            _ => return Err(invalid("account")),
        };
        let requires_auth = match response.get("requiresOpenaiAuth") {
            None => None,
            Some(Value::Bool(value)) => Some(*value),
            Some(_) => return Err(invalid("account")),
        };
        if account.is_none() && requires_auth != Some(false) {
            return Ok(RuntimeSnapshot {
                account: None,
                models: Vec::new(),
            });
        }
        let mut models: Vec<RuntimeModel> = Vec::new();
        let mut cursor: Option<String> = None;
        for _ in 0..10 {
            let page = self
                .process
                .request(
                    "model/list",
                    json!({ "cursor": cursor, "limit": 100, "includeHidden": false }),
                )
                .await?;
            let (page, next) = parse_model_page(&page)?;
            for (model, hidden) in page {
                if hidden {
                    continue;
                }
                match models.iter_mut().find(|known| known.id == model.id) {
                    Some(known) => *known = model,
                    None => models.push(model),
                }
            }
            cursor = next;
            if cursor.is_none() {
                break;
            }
        }
        Ok(RuntimeSnapshot { account, models })
    }

    pub async fn start_chatgpt_login(&self) -> Result<Value, String> {
        if let Some(chatgpt) = &self.chatgpt {
            return chatgpt.login().await;
        }
        self.initialize().await?;
        parse_login(
            &self
                .process
                .request(
                    "account/login/start",
                    json!({ "type": "chatgpt", "useHostedLoginSuccessPage": true }),
                )
                .await?,
        )
    }

    pub async fn start_thread(&self, model_id: &str, cwd: &Path) -> Result<String, String> {
        self.initialize().await?;
        let response = self
            .process
            .request(
                "thread/start",
                json!({
                    "model": model_id,
                    "cwd": cwd,
                    "approvalPolicy": "unlessTrusted",
                    "sandbox": "readOnly",
                    "serviceName": "forge",
                    "dynamicTools": forge_dynamic_tools(),
                }),
            )
            .await?;
        nested_id(&response, "thread")
    }

    pub async fn resume_thread(&self, thread_id: &str, model_id: &str) -> Result<String, String> {
        self.initialize().await?;
        let response = self
            .process
            .request(
                "thread/resume",
                json!({ "threadId": thread_id, "model": model_id }),
            )
            .await?;
        nested_id(&response, "thread")
    }

    pub async fn start_turn(
        &self,
        thread_id: &str,
        message: &str,
        model_id: &str,
        effort: &str,
        cwd: &Path,
        client_user_message_id: &str,
    ) -> Result<String, String> {
        self.initialize().await?;
        let response = self
            .process
            .request(
                "turn/start",
                json!({
                    "threadId": thread_id,
                    "clientUserMessageId": client_user_message_id,
                    "input": [{ "type": "text", "text": message }],
                    "cwd": cwd,
                    "approvalPolicy": "unlessTrusted",
                    "approvalsReviewer": "user",
                    "sandboxPolicy": { "type": "readOnly" },
                    "model": model_id,
                    "effort": effort,
                }),
            )
            .await?;
        if response
            .get("turn")
            .and_then(|turn| turn.get("status"))
            .is_some_and(|status| !status.is_string())
        {
            return Err(invalid("turn"));
        }
        nested_id(&response, "turn")
    }

    pub async fn interrupt_turn(&self, thread_id: &str, turn_id: &str) -> Result<(), String> {
        self.initialize().await?;
        self.process
            .request(
                "turn/interrupt",
                json!({ "threadId": thread_id, "turnId": turn_id }),
            )
            .await
            .map(|_| ())
    }

    pub fn subscribe(&self, listener: Listener) -> Unsubscribe {
        self.process.subscribe(listener)
    }

    pub fn subscribe_requests(&self, listener: Listener) -> Unsubscribe {
        self.process.subscribe_requests(listener)
    }

    pub fn respond(&self, id: &Value, result: Value) {
        self.process.respond(id, result);
    }

    pub fn reject(&self, id: &Value, code: i64, message: &str) {
        self.process.reject(id, code, message);
    }

    pub fn stop(&self) {
        if let Some(chatgpt) = &self.chatgpt {
            chatgpt.cancel_login();
        }
        self.process.stop();
        if let Ok(mut initialized) = self.initialized.try_lock() {
            *initialized = None;
        }
    }

    /// [`Self::stop`] for application exit; returns once the group is gone or killed.
    pub fn stop_blocking(&self) {
        if let Some(chatgpt) = &self.chatgpt {
            chatgpt.cancel_login();
        }
        self.process.stop_blocking();
    }
}
