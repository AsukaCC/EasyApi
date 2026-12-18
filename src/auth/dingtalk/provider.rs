use crate::settings::dingtalk::Authorization;
use reqwest::{Client, RequestBuilder, Url};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

#[derive(Serialize, Deserialize)]
pub(in crate::auth) struct Profile {
    pub subject: String,
    pub corp_id: String,
    pub corp_user_id: String,
    pub username: String,
    pub nickname: String,
    pub email: String,
    pub resolved_email: String,
    pub primary_dept_id: i64,
    pub sync_dept_id: i64,
    pub member_app: String,
    pub require_email: bool,
}

pub(in crate::auth) struct Failure {
    pub code: &'static str,
    pub message: String,
}
fn failure() -> Failure {
    Failure {
        code: "upstream_error",
        message: "DingTalk request failed".into(),
    }
}
fn text<'a>(doc: &'a Value, key: &str) -> &'a str {
    doc[key].as_str().unwrap_or_default().trim()
}
async fn request(req: RequestBuilder) -> Result<Value, Failure> {
    let mut response = req.send().await.map_err(|_| failure())?;
    let status = response.status();
    let mut bytes = Zeroizing::new(Vec::new());
    while let Some(chunk) = response.chunk().await.map_err(|_| failure())? {
        if bytes.len() + chunk.len() > 1024 * 1024 {
            return Err(failure());
        }
        bytes.extend_from_slice(&chunk);
    }
    let doc: Value = serde_json::from_slice(&bytes).map_err(|_| failure())?;
    let error_code = doc["errcode"].as_i64().unwrap_or(0);
    if status != reqwest::StatusCode::OK || error_code != 0 || !text(&doc, "code").is_empty() {
        let code = if error_code != 0 {
            error_code.to_string()
        } else {
            text(&doc, "code").into()
        };
        // Keep provider tokens, staff data and URLs in upstream errors out of the redirect.
        let mut error = failure();
        if matches!(code.as_str(), "60011" | "60121") {
            error.code = "corp_rejected"
        }
        if error_code != 0
            || (!code.is_empty() && code.len() <= 8 && code.bytes().all(|b| b.is_ascii_digit()))
        {
            error.message = format!("dingtalk[{code}] request failed");
        }
        return Err(error);
    }
    Ok(doc)
}

struct Cached {
    key: [u8; 32],
    token: Zeroizing<String>,
    expires: Instant,
}
#[derive(Default)]
pub(crate) struct AppTokenCache(tokio::sync::Mutex<Option<Cached>>);
impl AppTokenCache {
    async fn token(
        &self,
        client: &Client,
        cfg: &Authorization,
    ) -> Result<Zeroizing<String>, Failure> {
        let mut hash = Sha256::new();
        for part in [
            cfg.client_id.as_str(),
            &cfg.secret,
            &cfg.token_url,
            cfg.info_url.as_str(),
        ] {
            hash.update((part.len() as u64).to_be_bytes());
            hash.update(part.as_bytes());
        }
        let key = hash.finalize().into();
        let mut cache = self.0.lock().await;
        if let Some(hit) = cache.as_ref()
            && hit.key == key
            && hit.expires > Instant::now()
        {
            return Ok(hit.token.clone());
        }
        let url = cfg
            .token_url
            .replacen("/oauth2/userAccessToken", "/oauth2/accessToken", 1);
        let doc = request(
            client
                .post(url)
                .json(&json!({"appKey":cfg.client_id,"appSecret":cfg.secret.as_str()})),
        )
        .await?;
        let value = text(&doc, "accessToken");
        if value.is_empty() {
            return Err(failure());
        }
        let token = Zeroizing::new(value.to_owned());
        let ttl = doc["expireIn"].as_u64().unwrap_or_default();
        let ttl = if ttl > 200 { ttl - 200 } else { ttl };
        if let Some(expires) = Instant::now().checked_add(Duration::from_secs(ttl)) {
            *cache = Some(Cached {
                key,
                token: token.clone(),
                expires,
            });
        }
        Ok(token)
    }
}

fn oapi(cfg: &Authorization, path: &str, token: &str) -> Result<Url, Failure> {
    let mut url = cfg.info_url.clone();
    if !url.path().contains("/contact/users/me") {
        return Ok(url);
    }
    if let Some(host) = url.host_str().and_then(|s| s.strip_prefix("api.")) {
        let host = format!("oapi.{host}");
        url.set_host(Some(&host)).map_err(|_| failure())?;
    }
    url.set_path(path);
    url.set_fragment(None);
    url.set_query(None);
    url.query_pairs_mut().append_pair("access_token", token);
    Ok(url)
}

async fn staff(
    client: &Client,
    cfg: &Authorization,
    cache: &AppTokenCache,
    subject: &str,
) -> Result<Value, Failure> {
    let token = cache.token(client, cfg).await?;
    let user = request(
        client
            .post(oapi(cfg, "/topapi/user/getbyunionid", &token)?)
            .json(&json!({"unionid":subject})),
    )
    .await?;
    let id = text(&user["result"], "userid");
    if id.is_empty() {
        return Err(failure());
    }
    let mut doc = request(
        client
            .post(oapi(cfg, "/topapi/v2/user/get", &token)?)
            .json(&json!({"userid":id})),
    )
    .await?;
    let row = doc["result"].take();
    if text(&row, "userid") != id {
        return Err(failure());
    }
    Ok(row)
}

pub(super) async fn fetch(
    cfg: &Authorization,
    cache: &AppTokenCache,
    code: &str,
) -> Result<Profile, Failure> {
    let client = Client::builder()
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| failure())?;
    let token = request(client.post(&cfg.token_url).json(&json!({
        "clientId": cfg.client_id,
        "clientSecret": cfg.secret.as_str(),
        "code": code,
        "grantType": "authorization_code"
    })))
    .await?;
    let access = text(&token, "accessToken");
    if access.is_empty() {
        return Err(failure());
    }
    if !matches!(cfg.policy.as_str(), "none" | "" | "internal_only") {
        return Err(Failure {
            code: "corp_rejected",
            message: String::new(),
        });
    }
    let user = request(
        client
            .get(cfg.info_url.clone())
            .header("x-acs-dingtalk-access-token", access),
    )
    .await?;
    let subject = user["unionId"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(failure)?;
    let row = match staff(&client, cfg, cache, subject).await {
        Ok(v) => v,
        Err(e) if cfg.policy == "internal_only" => return Err(e),
        Err(_) => Value::Null,
    };
    let extension = || {
        serde_json::from_str::<Value>(text(&row, "extension"))
            .ok()
            .map(|v| text(&v, "企业邮箱").to_owned())
            .unwrap_or_default()
    };
    let email = ["org_email", "email"]
        .into_iter()
        .map(|k| text(&row, k))
        .find(|v| !v.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(extension);
    let nick = text(&user, "nick");
    let resolved_email = if cfg.require_email {
        email.clone()
    } else {
        format!(
            "dingtalk-{}@dingtalk-connect.invalid",
            subject.to_lowercase()
        )
    };
    Ok(Profile {
        resolved_email,
        subject: subject.into(),
        corp_id: text(&token, "corpId").into(),
        corp_user_id: text(&row, "userid").into(),
        username: text(&row, "name").into(),
        nickname: if nick.is_empty() {
            text(&row, "nickname")
        } else {
            nick
        }
        .into(),
        email,
        sync_dept_id: row["dept_id_list"]
            .as_array()
            .and_then(|ids| {
                ids.iter()
                    .filter_map(Value::as_i64)
                    .find(|v| *v > 1)
                    .or_else(|| ids.first().and_then(Value::as_i64))
            })
            .unwrap_or(0),
        primary_dept_id: row["dept_id_list"]
            .as_array()
            .and_then(|v| v.first())
            .and_then(Value::as_i64)
            .unwrap_or(0),
        member_app: if cfg.policy == "internal_only" {
            cfg.client_id.clone()
        } else {
            String::new()
        },
        require_email: cfg.require_email,
    })
}

pub(super) async fn department_path(
    cfg: &Authorization,
    cache: &AppTokenCache,
    mut id: i64,
) -> Result<String, Failure> {
    let client = Client::builder()
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| failure())?;
    let token = cache.token(&client, cfg).await?;
    let mut visited = std::collections::HashSet::new();
    let mut parts = Vec::new();
    while id > 0 && visited.len() < 50 && visited.insert(id) {
        let doc = request(
            client
                .post(oapi(cfg, "/topapi/v2/department/get", &token)?)
                .json(&json!({"dept_id":id,"language":"zh_CN"})),
        )
        .await?;
        let dept = &doc["result"];
        if dept["dept_id"].as_i64() != Some(id) {
            return Err(failure());
        }
        let name = text(dept, "name");
        if !name.is_empty() {
            parts.push(name.to_owned())
        }
        id = dept["parent_id"].as_i64().unwrap_or(0);
    }
    parts.pop();
    parts.reverse();
    Ok(parts.join("/"))
}
