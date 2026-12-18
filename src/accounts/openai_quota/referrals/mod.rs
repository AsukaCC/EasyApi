use super::*;
use axum::{Json, extract::rejection::JsonRejection, response::IntoResponse};
use upstream::{program, query, referral_client};
mod upstream;

pub(in crate::accounts) const SNAPSHOT: &str = "codex_referral_snapshot";
const PROGRAM_CHANGED: Error = Error::ProxyFailure(
    StatusCode::CONFLICT,
    "OPENAI_REFERRAL_PROGRAM_CHANGED",
    "refresh invitation eligibility before sending",
);

struct Request {
    store: Store,
    actor: AdminCredential,
    id: String,
    op: Operation,
    restricted: bool,
}
impl Request {
    async fn new(
        store: Store,
        actor: AdminCredential,
        raw: String,
        op: Operation,
    ) -> WebResult<Self> {
        let id = account_id(&raw).map_err(|_| Error::Bad("Invalid account ID"))?;
        let permission = match op {
            Operation::ReferralInvite => ScopedPermission::OpenAIReferralInvite,
            _ => ScopedPermission::OpenAIReferralRead,
        };
        let mut db = store.0.acquire().await.map_err(Error::from)?;
        let restricted =
            crate::accounts::openai_oauth::authorized(&mut db, &actor, permission).await?;
        Ok(Self {
            store,
            actor,
            id,
            op,
            restricted,
        })
    }

    fn public_error(&self, err: axum::response::ErrorResponse) -> Response {
        let response = WebResult::<Response>::Err(err).into_response();
        if !self.restricted {
            return response;
        }
        let (status, message) = match response.status().as_u16() {
            400 => (StatusCode::BAD_REQUEST, "请求参数无效"),
            403 => (StatusCode::FORBIDDEN, "操作未授权"),
            404 => (StatusCode::NOT_FOUND, "账户不存在"),
            409 => (StatusCode::CONFLICT, "账户正在处理，请稍后重试"),
            502 => (StatusCode::BAD_GATEWAY, "上游刷新失败"),
            _ => (StatusCode::SERVICE_UNAVAILABLE, "账户服务暂不可用"),
        };
        Error::ProxyFailure(status, "", message).into_response()
    }

    async fn prepare(&self) -> WebResult<Source> {
        prepare(&self.store, &self.actor, &self.id, self.op).await
    }

    async fn current(&self, db: &mut sqlx::SqliteConnection, before: &Source) -> WebResult<Source> {
        let current = Source::load(&self.store, db, &self.actor, &self.id, self.op).await?;
        if !before.same_source(&current) || program(before) != program(&current) {
            return Err(PROGRAM_CHANGED.into());
        }
        Ok(current)
    }

    async fn persist(&self, before: &Source, mut value: Value) -> WebResult<(Value, bool)> {
        let mut tx = self
            .store
            .0
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(Error::from)?;
        let current = self.current(&mut tx, before).await?;
        if (self.restricted || current.scope.is_some())
            && let Some(obj) = value.as_object_mut()
        {
            for field in ["title", "description", "rules", "grants"] {
                obj.remove(field);
            }
        }
        let result = if current.can_read_referrals {
            value.clone()
        } else {
            Value::Null
        };
        let saved = current.can_replace(before, SNAPSHOT)
            && repo::save(
                &self.store,
                &mut tx,
                &self.id,
                [(SNAPSHOT.to_owned(), value)].into_iter().collect(),
            )
            .await
            .is_ok()
            && tx.commit().await.is_ok();
        if matches!(self.op, Operation::ReferralInvite) && !saved {
            return Ok((Value::Null, false));
        }
        Ok((result, saved))
    }

    async fn refresh(&self) -> WebResult<Response> {
        let before = self.prepare().await?;
        let value = query(&referral_client(&before)?, &before).await?;
        let (eligibility, saved) = self.persist(&before, value).await?;
        Ok(proxies::success(
            json!({"eligibility":eligibility,"cache_persisted":saved}),
        ))
    }

    async fn submit(
        &self,
        body: Result<Json<Invite>, JsonRejection>,
    ) -> WebResult<(Source, reqwest::Client, String)> {
        {
            let mut tx = self.store.0.begin().await.map_err(Error::from)?;
            Source::load(&self.store, &mut tx, &self.actor, &self.id, self.op).await?;
            tx.commit().await.map_err(Error::from)?;
        }
        let Json(input) = body.map_err(|_| Error::Bad("Invalid invitation request"))?;
        let email = input.email.trim();
        if email.len() > 254
            || input.email.contains(['\r', '\n'])
            || email.parse::<lettre::Address>().is_err()
        {
            return Err(Error::ProxyFailure(
                StatusCode::BAD_REQUEST,
                "OPENAI_REFERRAL_INVALID_EMAIL",
                "enter one valid email address",
            )
            .into());
        }
        let before = self.prepare().await?;
        let selected = program(&before);
        if input.program_id != selected {
            return Err(PROGRAM_CHANGED.into());
        }
        let client = referral_client(&before)?;
        let eligibility = query(&client, &before).await?;
        if eligibility["available_invites"].as_i64().unwrap_or(0) <= 0 {
            return Err(Error::ProxyFailure(
                StatusCode::CONFLICT,
                "OPENAI_REFERRAL_UNAVAILABLE",
                "no invitations are currently available",
            )
            .into());
        }
        if eligibility["requires_explicit_confirmation"]
            .as_bool()
            .unwrap_or(true)
            && !input.confirmed
        {
            return Err(Error::ProxyFailure(
                StatusCode::BAD_REQUEST,
                "OPENAI_REFERRAL_CONFIRMATION_REQUIRED",
                "confirm the recipient's consent before sending",
            )
            .into());
        }
        let current = {
            let mut tx = self.store.0.begin().await.map_err(Error::from)?;
            let current = self.current(&mut tx, &before).await?;
            tx.commit().await.map_err(Error::from)?;
            current
        };
        upstream::send(&client, selected, email).await?;
        Ok((current, client, email.to_owned()))
    }
}

pub(in crate::accounts) async fn refresh(
    State(store): State<Store>,
    actor: AdminCredential,
    Path(id): Path<String>,
) -> WebResult<Response> {
    let request = Request::new(store, actor, id, Operation::ReferralRead).await?;
    Ok(request
        .refresh()
        .await
        .unwrap_or_else(|e| request.public_error(e)))
}

#[derive(Default, serde::Deserialize)]
#[serde(default)]
pub(in crate::accounts) struct Invite {
    email: String,
    program_id: String,
    confirmed: bool,
}

pub(in crate::accounts) async fn invite(
    State(store): State<Store>,
    actor: AdminCredential,
    Path(id): Path<String>,
    body: Result<Json<Invite>, JsonRejection>,
) -> WebResult<Response> {
    let request = Request::new(store, actor, id, Operation::ReferralInvite).await?;
    let (source, client, email) = match request.submit(body).await {
        Ok(v) => v,
        Err(e) => return Ok(request.public_error(e)),
    };
    // Once acknowledged by the provider, cache maintenance must survive a disconnected browser.
    let task = tokio::spawn(async move {
        let reload = async {
            let mut tx = request.store.0.begin().await.map_err(Error::from)?;
            let current = request.current(&mut tx, &source).await?;
            tx.commit().await.map_err(Error::from)?;
            Ok::<_, axum::response::ErrorResponse>(query(&client, &current).await?)
        };
        let value = tokio::time::timeout(Duration::from_secs(8), reload)
            .await
            .ok()
            .and_then(Result::ok);
        let failed = value.is_none();
        let (eligibility, saved) = tokio::time::timeout(
            Duration::from_secs(3),
            request.persist(&source, value.unwrap_or(Value::Null)),
        )
        .await
        .ok()
        .and_then(Result::ok)
        .unwrap_or((Value::Null, false));
        (eligibility, saved, failed)
    });
    let (eligibility, saved, failed) = task.await.unwrap_or((Value::Null, false, true));
    Ok(proxies::success(
        json!({"email":email,"sent":true,"eligibility":eligibility,"cache_persisted":saved,"refresh_failed":failed}),
    ))
}
