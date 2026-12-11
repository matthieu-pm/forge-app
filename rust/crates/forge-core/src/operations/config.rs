//! Server-only configuration contracts. Reports never contain input values.
use super::{Env, js_len, monitor, peer, var};
use crate::text::trim;
use regex::Regex;
use serde::Serialize;
use serde_json::{Value, json};
use std::sync::LazyLock;
use url::Url;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Issue {
    pub variable: String,
    pub requirement: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Report {
    pub service: String,
    pub environment: String,
    pub ready: bool,
    pub issues: Vec<Issue>,
}

impl Report {
    pub fn to_value(&self) -> Value {
        json!({
            "service": self.service,
            "environment": self.environment,
            "ready": self.ready,
            "issues": self.issues,
        })
    }
    /// `ServiceConfigurationError`'s message: variable names only.
    pub fn error(&self) -> String {
        format!(
            "Invalid {} configuration: {}. Values are redacted.",
            self.service,
            self.issues
                .iter()
                .map(|i| format!("{} {}", i.variable, i.requirement))
                .collect::<Vec<_>>()
                .join("; ")
        )
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Options<'a> {
    pub job: Option<&'a str>,
    pub operation: Option<&'a str>,
}

const CALL_PROVIDERS: [(&str, &str); 3] = [
    ("google", "GOOGLE_MEET"),
    ("teams", "MICROSOFT_TEAMS"),
    ("zoom", "ZOOM"),
];
const LOOPBACK: [&str; 3] = ["localhost", "127.0.0.1", "[::1]"];

/// One selection contract for startup, factories and operational identity.
pub fn file_storage(env: &Env) -> (String, Vec<Issue>) {
    let value = |k: &str| var(env, k).unwrap_or("");
    let deployed = value("NODE_ENV") == "production"
        || value("VERCEL") == "1"
        || !value("VERCEL_ENV").is_empty()
        || (!value("FORGE_ENVIRONMENT").is_empty() && value("FORGE_ENVIRONMENT") != "development");
    let adapter = match value("FORGE_AGENT_BLOB_ADAPTER") {
        "" if deployed => "vercel-private",
        "" => "local",
        other => other,
    };
    let mut issues = Vec::new();
    let mut add = |variable: &str, requirement: &str| {
        issues.push(Issue {
            variable: variable.into(),
            requirement: requirement.into(),
        });
    };
    if !["local", "vercel-private"].contains(&adapter) || (deployed && adapter == "local") {
        add(
            "FORGE_AGENT_BLOB_ADAPTER",
            "must select vercel-private in deployed environments; local is development only",
        );
    }
    if adapter == "vercel-private" {
        let store = value("BLOB_STORE_ID");
        if !store
            .strip_prefix("store_")
            .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric()))
        {
            add("BLOB_STORE_ID", "must identify the private Blob store");
        }
        let token = value("BLOB_READ_WRITE_TOKEN");
        if trim(token).is_empty() {
            add(
                "BLOB_READ_WRITE_TOKEN",
                "is required for private file storage",
            );
        } else if token.split('_').nth(3)
            != var(env, "BLOB_STORE_ID")
                .map(|s| s.replacen("store_", "", 1))
                .as_deref()
        {
            add("BLOB_READ_WRITE_TOKEN", "must belong to BLOB_STORE_ID");
        }
    }
    (adapter.into(), issues)
}

fn safe_url(value: &str, secure: bool, allow_path: bool) -> bool {
    let Ok(url) = Url::parse(value) else {
        return false;
    };
    let host = monitor::hostname(&url);
    (url.scheme() == "https" || (!secure && url.scheme() == "http"))
        && !(secure && LOOPBACK.contains(&host.as_str()))
        && url.username().is_empty()
        && url.password().is_none_or(str::is_empty)
        && url.query().is_none_or(str::is_empty)
        && url.fragment().is_none_or(str::is_empty)
        && (allow_path || url.path() == "/")
}

fn resolve_auth_url(env: &Env) -> Option<String> {
    match var(env, "BETTER_AUTH_URL") {
        Some(url) if !url.is_empty() => Some(url.into()),
        _ if var(env, "VERCEL_ENV") == Some("preview")
            && var(env, "VERCEL_URL").is_some_and(|u| !u.is_empty()) =>
        {
            Some(format!("https://{}", var(env, "VERCEL_URL").unwrap()))
        }
        _ => None,
    }
}

struct Inspector<'a> {
    env: &'a Env,
    deployed: bool,
    issues: Vec<Issue>,
}

impl Inspector<'_> {
    fn add(&mut self, variable: &str, requirement: &str) {
        if !self.issues.iter().any(|i| i.variable == variable) {
            self.issues.push(Issue {
                variable: variable.into(),
                requirement: requirement.into(),
            });
        }
    }
    fn get(&self, name: &str) -> Option<&str> {
        var(self.env, name)
    }
    fn required(&mut self, name: &str, valid: impl Fn(&str) -> bool, requirement: &str) {
        let ok = self
            .get(name)
            .is_some_and(|value| !trim(value).is_empty() && valid(value));
        if !ok {
            self.add(name, requirement);
        }
    }
    fn present(&mut self, name: &str) {
        self.required(name, |_| true, "is required");
    }
    fn flag(&mut self, name: &str, fallback: bool) -> bool {
        match self.get(name) {
            None | Some("") => fallback,
            Some(value) => {
                let enabled = value != "false";
                if !["true", "false"].contains(&value) {
                    self.add(name, "must be true or false");
                }
                enabled
            }
        }
    }
    fn agent_flag(&mut self, name: &str) -> bool {
        match self.get(name) {
            None | Some("") => true,
            Some(value) => {
                let value = trim(value).to_lowercase();
                if !["true", "false", "1", "0", "on", "off", "yes", "no"].contains(&value.as_str())
                {
                    self.add(name, "must be a boolean flag");
                }
                !["0", "false", "off", "no"].contains(&value.as_str())
            }
        }
    }
    fn secret(&mut self, name: &str) {
        static PLACEHOLDER: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"(?i)replace-with|example|change.?me").unwrap());
        let deployed = self.deployed;
        self.required(
            name,
            |value| js_len(trim(value)) >= 32 && (!deployed || !PLACEHOLDER.is_match(value)),
            "must contain at least 32 characters and must not be a deployment placeholder",
        );
    }
    /// A missing derived value falls back to the variable itself, matching the
    /// reference's default parameter.
    fn origin(&mut self, name: &str, secure: bool, allow_path: bool, value: Option<String>) {
        let value = value.or_else(|| self.get(name).map(str::to_owned));
        if !value
            .as_deref()
            .is_some_and(|v| !trim(v).is_empty() && safe_url(v, secure, allow_path))
        {
            self.add(name, "must be a safe application URL");
        }
    }
    fn database(&mut self) {
        self.required(
            "DATABASE_URL",
            |value| {
                Url::parse(value).is_ok_and(|url| {
                    ["postgres", "postgresql"].contains(&url.scheme())
                        && url.host_str().is_some_and(|h| !h.is_empty())
                        && url.path().len() > 1
                })
            },
            "must be a Postgres connection URL",
        );
    }
    fn encryption_key(&mut self) {
        self.required(
            "FORGE_MODEL_CREDENTIAL_KEK",
            |value| {
                value.len() == 44
                    && value.ends_with('=')
                    && value[..43]
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/')
            },
            "must be a base64-encoded 32-byte key",
        );
    }
    fn blob(&mut self) {
        for issue in file_storage(self.env).1 {
            self.add(&issue.variable, &issue.requirement);
        }
    }
    fn calls(&mut self, force: bool) {
        let providers = crate::calls::selected_providers(self.env);
        let enabled = self.flag("FORGE_CALLS_ENABLED", !providers.is_empty());
        if force && !enabled {
            self.add(
                "FORGE_CALLS_ENABLED",
                "must be enabled for the Calls sync job",
            );
        }
        if !enabled {
            return;
        }
        let known = |p: &str| {
            CALL_PROVIDERS
                .iter()
                .find(|(id, _)| *id == p)
                .map(|(_, prefix)| *prefix)
        };
        if providers.is_empty() || providers.iter().any(|p| known(p).is_none()) {
            self.add(
                "FORGE_CALLS_PROVIDERS",
                "must select one or more supported providers: google, teams, zoom",
            );
        }
        for provider in &providers {
            let Some(prefix) = known(provider) else {
                continue;
            };
            self.present(&format!("FORGE_{prefix}_CLIENT_ID"));
            self.present(&format!("FORGE_{prefix}_CLIENT_SECRET"));
        }
        let deployed = self.deployed;
        self.origin("BETTER_AUTH_URL", deployed, false, None);
        self.encryption_key();
        // Synchronization always attempts recap generation.
        self.present("OPENAI_API_KEY");
    }
    fn desktop_server(&mut self) {
        if !self.flag("FORGE_DESKTOP_RELEASE_ENABLED", false) {
            return;
        }
        self.origin("FORGE_DESKTOP_DOWNLOAD_ORIGIN", true, false, None);
        self.secret("FORGE_DESKTOP_RELEASE_API_SECRET");
    }
    fn release_storage(&mut self) {
        if self.get("R2_ENDPOINT").is_some_and(|v| !v.is_empty()) {
            self.origin("R2_ENDPOINT", true, true, None);
        } else {
            self.required(
                "R2_ACCOUNT_ID",
                |v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'),
                "must be a valid account identifier",
            );
        }
        for name in [
            "R2_ACCESS_KEY_ID",
            "R2_SECRET_ACCESS_KEY",
            "R2_DESKTOP_RELEASE_BUCKET",
        ] {
            self.present(name);
        }
    }
    fn release_api(&mut self) {
        self.origin("FORGE_RELEASE_API_ORIGIN", true, false, None);
        self.secret("FORGE_DESKTOP_RELEASE_API_SECRET");
    }
}

pub fn inspect(env: &Env, service: &str, options: Options<'_>) -> Report {
    let mut inspector = Inspector {
        env,
        deployed: false,
        issues: Vec::new(),
    };
    if crate::features::FeatureRollouts::parse(var(env, "FORGE_FEATURE_ROLLOUTS")).is_err() {
        inspector.issues.push(Issue {
            variable: "FORGE_FEATURE_ROLLOUTS".into(),
            requirement: "must configure supported modes and explicit workspace IDs".into(),
        });
    }
    let configured = monitor::environment(env);
    let known = ["development", "staging", "production"].contains(&configured.as_str());
    let environment = if known {
        configured.clone()
    } else {
        "production".into()
    };
    if !known {
        inspector.add(
            "FORGE_ENVIRONMENT",
            "must select development, staging or production",
        );
    }
    if environment == "development"
        && (var(env, "VERCEL_ENV") == Some("production")
            || var(env, "NODE_ENV") == Some("production"))
    {
        inspector.add(
            "FORGE_ENVIRONMENT",
            "cannot downgrade a production process to development",
        );
    }
    let deployed = environment != "development";
    inspector.deployed = deployed;
    let s = &mut inspector;
    if service != "release" {
        if s.flag("AGENT_FAKE_RUNTIME_ENABLED", false) && deployed {
            s.add(
                "AGENT_FAKE_RUNTIME_ENABLED",
                "is forbidden outside development",
            );
        }
        if s.flag("EVE_EVAL_FIXTURE_MODE", false) && deployed {
            s.add("EVE_EVAL_FIXTURE_MODE", "is forbidden outside development");
        }
    }
    if service == "runtime" && s.get("EVE_EVAL_FIXTURE_MODE") != Some("true") {
        s.origin("FORGE_APP_ORIGIN", deployed, false, peer::app_origin(env));
        s.secret("FORGE_AGENT_CHANNEL_SECRET");
    }
    if service == "app" {
        app(s, env, &environment);
    }
    if service == "jobs" {
        s.database();
        if options.job.is_none() {
            s.add("FORGE_CONFIG_JOB", "must select a job profile");
        }
        if options.job == Some("calls-sync") {
            s.calls(true);
        }
        if matches!(options.job, Some("agent-retention" | "product-retention")) {
            s.blob();
        }
        if options.job == Some("product-retention")
            && s.flag("FORGE_DESKTOP_RELEASE_ENABLED", false)
        {
            s.release_storage();
        }
    }
    if service == "release" {
        let operation = options.operation.unwrap_or("package");
        if matches!(operation, "package" | "prepare") {
            s.origin("FORGE_DESKTOP_APP_ORIGIN", true, false, None);
            if s.get("FORGE_DESKTOP_UPDATE_BASE_URL")
                .is_some_and(|v| !v.is_empty())
            {
                s.origin("FORGE_DESKTOP_UPDATE_BASE_URL", true, true, None);
            }
            let signing = [
                "APPLE_SIGNING_IDENTITY",
                "APPLE_ID",
                "APPLE_APP_SPECIFIC_PASSWORD",
                "APPLE_TEAM_ID",
            ];
            if deployed
                || signing
                    .iter()
                    .any(|n| s.get(n).is_some_and(|v| !trim(v).is_empty()))
            {
                for name in signing {
                    s.present(name);
                }
            }
        }
        if operation == "upload" {
            s.release_storage();
            s.release_api();
        }
        if matches!(operation, "promote" | "pause") {
            s.release_api();
            if operation == "promote" {
                s.origin("FORGE_DESKTOP_DOWNLOAD_ORIGIN", true, false, None);
            }
        }
    }
    Report {
        service: service.into(),
        environment,
        ready: inspector.issues.is_empty(),
        issues: inspector.issues,
    }
}

fn app(s: &mut Inspector<'_>, env: &Env, environment: &str) {
    let deployed = s.deployed;
    let scheduler = |s: &mut Inspector<'_>, name: &str| {
        if s.get(name)
            .is_some_and(|v| !["vercel", "cloudflare"].contains(&v))
        {
            s.add(name, "must select vercel or cloudflare");
        }
    };
    if s.flag("FORGE_CYCLE_ROLLOVER_JOBS_ENABLED", false) {
        s.secret("CRON_SECRET");
    }
    if s.flag("FORGE_SLA_JOBS_ENABLED", false) {
        s.secret("CRON_SECRET");
        scheduler(s, "FORGE_SLA_SCHEDULER_DRIVER");
    }
    if s.flag("FORGE_LOOPS_ENABLED", false) {
        scheduler(s, "FORGE_LOOP_SCHEDULER_DRIVER");
        s.secret("CRON_SECRET");
        s.secret("FORGE_LOOP_WEBHOOK_SECRET");
    }
    if s.flag("FORGE_ISSUE_RETENTION_ENABLED", false) {
        s.secret("FORGE_ISSUE_RETENTION_SECRET");
    }
    if s.flag("FORGE_INBOX_DELIVERY_ENABLED", false) {
        s.secret("FORGE_INBOX_DELIVERY_SECRET");
    }
    if s.flag("FORGE_OPERATIONS_MONITOR_ENABLED", false) {
        s.origin("FORGE_OPERATIONS_WEBHOOK_URL", deployed, true, None);
        s.secret("FORGE_OPERATIONS_WEBHOOK_TOKEN");
        s.secret("CRON_SECRET");
        if let Some(jobs) = s.get("FORGE_MONITORED_JOBS")
            && (jobs.is_empty() || jobs.split(',').any(|k| !monitor::JOB_NAMES.contains(&k)))
        {
            s.add(
                "FORGE_MONITORED_JOBS",
                "must select supported scheduled jobs",
            );
        }
        for name in [
            "FORGE_MONITOR_OUTBOX",
            "FORGE_MONITOR_UPLOADS",
            "FORGE_MONITOR_ACCOUNT_JOURNEY",
            "FORGE_MONITOR_ISSUE_JOURNEY",
        ] {
            s.flag(name, false);
        }
    }
    s.database();
    s.origin("BETTER_AUTH_URL", deployed, false, resolve_auth_url(env));
    s.secret("BETTER_AUTH_SECRET");
    if environment == "production" || s.get("FORGE_EXTERNAL_INTEGRATIONS") == Some("sandbox") {
        s.present("RESEND_API_KEY");
        static SENDER: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"^[^\r\n]+@[^\r\n]+\.[^\r\n]+$").unwrap());
        s.required(
            "RESEND_FROM_EMAIL",
            |v| SENDER.is_match(v),
            "must be a mail sender address",
        );
    }
    if s.agent_flag("FORGE_FEATURE_AGENT_UI") {
        if s.agent_flag("FORGE_FEATURE_AGENT_EVE_RUNTIME")
            && s.get("AGENT_FAKE_RUNTIME_ENABLED") != Some("true")
        {
            s.origin(
                "EVE_AGENT_RUNTIME_URL",
                deployed,
                false,
                peer::runtime_origin(env),
            );
            s.secret("FORGE_AGENT_CHANNEL_SECRET");
            s.secret("FORGE_AGENT_MODEL_ACCESS_SECRET");
        }
        s.secret("FORGE_AGENT_CAPABILITY_SECRET");
        if s.get("FORGE_AGENT_ARTIFACT_SECRET")
            .is_some_and(|v| !v.is_empty())
        {
            s.secret("FORGE_AGENT_ARTIFACT_SECRET");
        }
        if s.agent_flag("FORGE_FEATURE_AGENT_CODEX_LOCAL") {
            s.secret("FORGE_AGENT_LOCAL_INGEST_SECRET");
        }
        if s.agent_flag("FORGE_FEATURE_AGENT_MODEL_CONNECTIONS") {
            s.secret("FORGE_AGENT_MODEL_ACCESS_SECRET");
            s.encryption_key();
        }
    }
    s.blob();
    s.calls(false);
    s.desktop_server();
    let billing = s.flag("FORGE_BILLING_ENABLED", false);
    let webhooks = s.flag("FORGE_BILLING_WEBHOOKS_ENABLED", false);
    if billing || webhooks {
        s.required(
            "POLAR_ENVIRONMENT",
            |v| ["sandbox", "production"].contains(&v),
            "must select sandbox or production",
        );
        if environment == "production" && s.get("POLAR_ENVIRONMENT") != Some("production") {
            s.add("POLAR_ENVIRONMENT", "must select production");
        }
        s.present("POLAR_WEBHOOK_SECRET");
    }
    if billing {
        s.present("POLAR_ACCESS_TOKEN");
        static PRODUCT: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(
                r"(?i)^[0-9a-f]{8}-[0-9a-f]{4}-[1-8][0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$",
            )
            .unwrap()
        });
        for name in [
            "POLAR_STARTER_EUR_PRODUCT_ID",
            "POLAR_STARTER_USD_PRODUCT_ID",
            "POLAR_PLUS_EUR_PRODUCT_ID",
            "POLAR_PLUS_USD_PRODUCT_ID",
        ] {
            s.required(name, |v| PRODUCT.is_match(v), "must be a product UUID");
        }
    }
}

pub fn assert(env: &Env, service: &str, options: Options<'_>) -> Result<Report, Report> {
    let report = inspect(env, service, options);
    if report.ready {
        Ok(report)
    } else {
        Err(report)
    }
}
