use super::smtp::{PLACEHOLDER, escape};
use crate::{
    Store,
    auth::{Admin, chinese_locale},
};
use axum::{
    Json, Router,
    extract::{Path, State, rejection::JsonRejection},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use chrono::{DateTime, FixedOffset, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    sync::LazyLock,
};

#[derive(Deserialize)]
struct Catalog {
    events: Vec<Event>,
    samples: HashMap<String, HashMap<String, String>>,
}
#[derive(Deserialize)]
struct Event {
    value: String,
    label: String,
    description: String,
    category: String,
    optional: bool,
    placeholders: Vec<String>,
    official: HashMap<String, Official>,
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Official {
    subject: String,
    #[serde(rename = "HTML", alias = "Html")]
    html: String,
}

// Official documents and sample values from the pinned upstream notification_email_service.go.
static CATALOG: LazyLock<Catalog> = LazyLock::new(|| {
    serde_json::from_str(include_str!("mail_templates/catalog.json"))
        .expect("bundled mail template catalog")
});

#[derive(Deserialize, Default)]
#[serde(default)]
struct Draft {
    subject: String,
    html: String,
}
#[derive(Deserialize, Serialize)]
struct Stored {
    subject: String,
    html: String,
    updated_at: Option<DateTime<FixedOffset>>,
}

struct Selection {
    event: &'static Event,
    locale: &'static str,
}

impl Selection {
    fn lookup(raw: &str, locale: &str) -> Result<Self, Failure> {
        let name = raw.trim().to_ascii_lowercase();
        let event = CATALOG
            .events
            .iter()
            .find(|e| e.value == name)
            .ok_or_else(|| Failure::Input(format!("unsupported email template event: {raw}")))?;
        Ok(Self {
            event,
            locale: if chinese_locale(locale) { "zh" } else { "en" },
        })
    }
    fn key(&self) -> String {
        format!(
            "notification_email_template:{}:{}",
            self.event.value, self.locale
        )
    }
    fn validate(&self, subject: &str, html: &str) -> Result<(), Failure> {
        let error = if subject.trim().is_empty() {
            Some("email subject cannot be empty")
        } else if subject.trim().chars().count() > 200 {
            Some("email subject cannot exceed 200 characters")
        } else if html.trim().is_empty() {
            Some("email html cannot be empty")
        } else if html.len() > 30_000 {
            Some("email html cannot exceed 30000 bytes")
        } else {
            None
        };
        if let Some(e) = error {
            return Err(Failure::Input(e.into()));
        }
        for cap in PLACEHOLDER
            .captures_iter(subject)
            .chain(PLACEHOLDER.captures_iter(html))
        {
            let name = &cap[1];
            if !self.event.placeholders.iter().any(|p| p == name) {
                return Err(Failure::Input(format!(
                    "unsupported placeholder {{{{{name}}}}} for event {}",
                    self.event.value
                )));
            }
        }
        Ok(())
    }
    fn detail(&self, raw: Option<&str>, full: bool) -> Result<Value, Failure> {
        let official = &self.event.official[self.locale];
        let stored = raw
            .filter(|s| !s.trim().is_empty())
            .map(serde_json::from_str::<Stored>)
            .transpose()
            .map_err(|_| {
                Failure::Input("decode email template override: invalid stored template".into())
            })?;
        let (subject, html) = stored
            .as_ref()
            .map_or((official.subject.as_str(), official.html.as_str()), |s| {
                (s.subject.as_str(), s.html.as_str())
            });
        if stored.is_some() {
            self.validate(subject, html)?
        }
        let mut value = json!({"event":self.event.value,"locale":self.locale,"subject":subject});
        if full {
            value["html"] = json!(html);
            value["placeholders"] = json!(self.event.placeholders)
        }
        if let Some(custom) = stored {
            value["is_custom"] = json!(true);
            value["updated_at"] = json!(
                custom
                    .updated_at
                    .map(|t| t.to_rfc3339_opts(SecondsFormat::Secs, true))
                    .unwrap_or_else(|| "0001-01-01T00:00:00Z".into())
            );
        }
        Ok(value)
    }
    async fn read(&self, store: &Store) -> Result<Value, Failure> {
        let raw: Option<String> =
            sqlx::query_scalar("SELECT value FROM notification_email_templates WHERE name=?")
                .bind(self.key())
                .fetch_optional(&store.0)
                .await?;
        self.detail(raw.as_deref(), true)
    }
    async fn save(&self, store: &Store, draft: Draft) -> Result<Value, Failure> {
        self.validate(&draft.subject, &draft.html)?;
        let stored = Stored {
            subject: draft.subject.trim().to_owned(),
            html: draft.html,
            updated_at: Some(DateTime::<Utc>::from(std::time::SystemTime::now()).fixed_offset()),
        };
        let raw = serde_json::to_string(&stored).map_err(|_| Failure::Storage)?;
        sqlx::query("INSERT INTO notification_email_templates(name,value) VALUES(?,?) ON CONFLICT(name) DO UPDATE SET value=excluded.value")
            .bind(self.key()).bind(&raw).execute(&store.0).await?;
        self.detail(Some(&raw), true)
    }
    async fn restore(&self, store: &Store) -> Result<Value, Failure> {
        sqlx::query("DELETE FROM notification_email_templates WHERE name=?")
            .bind(self.key())
            .execute(&store.0)
            .await?;
        self.detail(None, true)
    }
}

enum Failure {
    Storage,
    Input(String),
}
impl From<sqlx::Error> for Failure {
    fn from(_: sqlx::Error) -> Self {
        Self::Storage
    }
}
impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        let (status, message) = match self {
            Self::Storage => (
                StatusCode::INTERNAL_SERVER_ERROR,
                "Internal server error".into(),
            ),
            Self::Input(s) => (StatusCode::BAD_REQUEST, s),
        };
        (
            status,
            Json(json!({"code":status.as_u16(),"message":message})),
        )
            .into_response()
    }
}
type Reply = Result<Json<Value>, Failure>;
fn success(value: Value) -> Reply {
    Ok(Json(json!({"code":0,"message":"success","data":value})))
}
fn body<T>(input: Result<Json<T>, JsonRejection>) -> Result<T, Failure> {
    input
        .map(|Json(v)| v)
        .map_err(|_| Failure::Input("Invalid request: invalid JSON body".into()))
}

pub(super) fn routes() -> Router<Store> {
    Router::new()
        .route("/api/v1/admin/settings/email-templates", get(list))
        .route(
            "/api/v1/admin/settings/email-templates/{event}/{locale}",
            get(detail).put(update),
        )
        .route(
            "/api/v1/admin/settings/email-templates/{event}/{locale}/restore-official",
            post(restore),
        )
        .route(
            "/api/v1/admin/settings/email-template-preview",
            post(preview),
        )
}

async fn list(_: Admin, State(store): State<Store>) -> Reply {
    success(catalog_response(&store).await?)
}

impl Store {
    pub fn notification_template_keys() -> impl Iterator<Item = String> {
        CATALOG.events.iter().flat_map(|event| {
            ["en", "zh"]
                .map(|locale| format!("notification_email_template:{}:{locale}", event.value))
        })
    }
}

async fn catalog_response(store: &Store) -> Result<Value, Failure> {
    let rows: Vec<(String, String)> =
        sqlx::query_as("SELECT name,value FROM notification_email_templates")
            .fetch_all(&store.0)
            .await?;
    let overrides: HashMap<_, _> = rows.into_iter().collect();
    let mut events = Vec::new();
    let mut templates = Vec::new();
    let mut seen = HashSet::new();
    let mut placeholders = Vec::new();
    for event in &CATALOG.events {
        let mut info = json!({"value":event.value,"label":event.label,"description":event.description,"category":event.category});
        if event.optional {
            info["optional"] = json!(true)
        }
        events.push(info);
        for name in &event.placeholders {
            if seen.insert(name) {
                placeholders.push(name)
            }
        }
        for locale in ["en", "zh"] {
            let selected = Selection { event, locale };
            templates.push(
                selected
                    .detail(overrides.get(&selected.key()).map(String::as_str), false)
                    .map_err(|_| Failure::Storage)?,
            );
        }
    }
    Ok(
        json!({"events":events,"locales":["en","zh"],"templates":templates,"placeholders":placeholders}),
    )
}
async fn detail(
    _: Admin,
    State(store): State<Store>,
    Path((event, locale)): Path<(String, String)>,
) -> Reply {
    success(Selection::lookup(&event, &locale)?.read(&store).await?)
}
async fn update(
    _: Admin,
    State(store): State<Store>,
    Path((event, locale)): Path<(String, String)>,
    input: Result<Json<Draft>, JsonRejection>,
) -> Reply {
    let draft = body(input)?;
    success(
        Selection::lookup(&event, &locale)?
            .save(&store, draft)
            .await?,
    )
}
async fn restore(
    _: Admin,
    State(store): State<Store>,
    Path((event, locale)): Path<(String, String)>,
) -> Reply {
    success(Selection::lookup(&event, &locale)?.restore(&store).await?)
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Preview {
    event: String,
    locale: String,
    subject: String,
    html: String,
    variables: HashMap<String, String>,
}

async fn preview(
    _: Admin,
    State(store): State<Store>,
    input: Result<Json<Preview>, JsonRejection>,
) -> Reply {
    success(render_preview(&store, body(input)?).await?)
}

async fn render_preview(store: &Store, mut draft: Preview) -> Result<Value, Failure> {
    let selection = Selection::lookup(&draft.event, &draft.locale)?;
    if draft.subject.trim().is_empty() || draft.html.trim().is_empty() {
        let current = selection.read(store).await?;
        if draft.subject.trim().is_empty() {
            draft.subject = current["subject"].as_str().ok_or(Failure::Storage)?.into()
        }
        if draft.html.trim().is_empty() {
            draft.html = current["html"].as_str().ok_or(Failure::Storage)?.into()
        }
    }
    selection.validate(&draft.subject, &draft.html)?;
    let mut variables = CATALOG.samples[selection.locale].clone();
    let site: String = sqlx::query_scalar("SELECT site_name FROM panel_settings WHERE singleton=1")
        .fetch_one(&store.0)
        .await?;
    if !site.trim().is_empty() {
        variables.insert("site_name".into(), site.trim().into());
    }
    variables.extend(draft.variables);
    Ok(
        json!({"subject":expand(&draft.subject,&variables,false),"html":expand(&draft.html,&variables,true)}),
    )
}

fn safe_url(value: &str) -> bool {
    value.trim().starts_with('/')
        || reqwest::Url::parse(value.trim())
            .is_ok_and(|u| matches!(u.scheme(), "http" | "https" | "mailto"))
}

fn expand(text: &str, variables: &HashMap<String, String>, html: bool) -> String {
    let rendered = PLACEHOLDER
        .replace_all(text, |cap: &regex::Captures<'_>| {
            let name = &cap[1];
            let mut v = variables.get(name).map_or("", String::as_str);
            if name.ends_with("_url") && !safe_url(v) {
                v = ""
            }
            if html {
                escape(v)
            } else {
                v.replace(['\r', '\n'], "")
            }
        })
        .into_owned();
    if html {
        rendered
    } else {
        rendered.replace(['\r', '\n'], "")
    }
}

pub(crate) async fn notification_message(
    store: &Store,
    event: &str,
    chinese: bool,
    vars: &HashMap<String, String>,
) -> anyhow::Result<(String, String)> {
    let selection = Selection::lookup(event, if chinese { "zh" } else { "en" })
        .map_err(|_| anyhow::anyhow!("unknown notification template"))?;
    let template = selection
        .read(store)
        .await
        .map_err(|_| anyhow::anyhow!("cannot read notification template"))?;
    Ok((
        expand(
            template["subject"]
                .as_str()
                .ok_or_else(|| anyhow::anyhow!("missing subject"))?,
            vars,
            false,
        ),
        expand(
            template["html"]
                .as_str()
                .ok_or_else(|| anyhow::anyhow!("missing body"))?,
            vars,
            true,
        ),
    ))
}

pub(super) fn official_message(
    event: &str,
    chinese: bool,
    vars: &HashMap<String, String>,
) -> anyhow::Result<(String, String)> {
    let selection = Selection::lookup(event, if chinese { "zh" } else { "en" })
        .map_err(|_| anyhow::anyhow!("unknown notification template"))?;
    let template = &selection.event.official[selection.locale];
    Ok((
        expand(&template.subject, vars, false),
        expand(&template.html, vars, true),
    ))
}

pub(crate) async fn balance_low_message(
    store: &Store,
    chinese: bool,
    fields: &[(&str, &str)],
) -> anyhow::Result<(String, String)> {
    let selection = Selection::lookup("balance.low", if chinese { "zh" } else { "en" })
        .map_err(|_| anyhow::anyhow!("missing balance template"))?;
    let vars: HashMap<String, String> = fields.iter().map(|&(k, v)| (k.into(), v.into())).collect();
    match selection.read(store).await {
        Ok(v) => Ok((
            expand(v["subject"].as_str().unwrap_or_default(), &vars, false),
            expand(v["html"].as_str().unwrap_or_default(), &vars, true),
        )),
        Err(_) => {
            let url = vars.get("recharge_url").map(String::as_str).unwrap_or("");
            let button = if safe_url(url) {
                format!(
                    "<a href=\"{}\" class=\"recharge-btn\">立即充值 / Top Up Now</a>",
                    escape(url)
                )
            } else {
                String::new()
            };
            let html = PLACEHOLDER.replace_all(
                include_str!("smtp/balance_low_legacy.html"),
                |cap: &regex::Captures<'_>| {
                    if &cap[1] == "recharge_block" {
                        button.clone()
                    } else {
                        escape(vars.get(&cap[1]).map_or("", String::as_str))
                    }
                },
            );
            Ok((
                expand(
                    "[{{site_name}}] 积分不足提醒 / Points Low Alert",
                    &vars,
                    false,
                ),
                html.into_owned(),
            ))
        }
    }
}

pub(crate) async fn notice_verification(
    store: &Store,
    email: &str,
    code: &str,
    chinese: bool,
) -> Result<(String, String), sqlx::Error> {
    let site: String = sqlx::query_scalar("SELECT site_name FROM panel_settings WHERE singleton=1")
        .fetch_one(&store.0)
        .await?;
    let site = if site.trim().is_empty() {
        "EasySub2api"
    } else {
        site.trim()
    };
    let selected = Selection::lookup(
        "notification_email.verify_code",
        if chinese { "zh" } else { "en" },
    )
    .map_err(|_| sqlx::Error::Protocol("notification template missing".into()))?;
    let content = selected.read(store).await;
    let name = email.split_once('@').map_or(email, |(s, _)| s);
    let fields = [
        ("site_name", site),
        ("recipient_name", name),
        ("recipient_email", email),
        ("verification_code", code),
        ("expires_in_minutes", "15"),
    ];
    let expand = |s: &str, html: bool| {
        PLACEHOLDER
            .replace_all(s, |cap: &regex::Captures<'_>| {
                let value = fields
                    .iter()
                    .find(|(k, _)| *k == &cap[1])
                    .map_or("", |(_, v)| *v);
                if html {
                    escape(value)
                } else {
                    value.to_owned()
                }
            })
            .into_owned()
    };
    let (subject, html) = match &content {
        Ok(v) => (
            v["subject"].as_str().unwrap_or_default(),
            v["html"].as_str().unwrap_or_default(),
        ),
        Err(_) => (
            "[{{site_name}}] 通知邮箱验证码 / Notification Email Verification",
            include_str!("smtp/notice_legacy.html"),
        ),
    };
    Ok((
        expand(subject, false).replace(['\r', '\n'], ""),
        expand(html, true),
    ))
}
