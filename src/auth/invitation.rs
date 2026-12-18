use super::{Error, Store, success};
use axum::{
    Json,
    extract::{State, rejection::JsonRejection},
};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
pub(super) struct Input {
    code: String,
}

impl Store {
    async fn invitation_preview(
        &self,
        body: Result<Json<Input>, JsonRejection>,
    ) -> Result<Value, Error> {
        self.backend_registration_guard().await?;
        let mut tx = self.0.begin().await?;
        let visible = crate::settings::affiliate(&mut tx)
            .await?
            .affiliate_user_visible;
        let enabled: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM registration_settings WHERE name='invitation_code_enabled' AND value='true')")
            .fetch_one(&mut *tx).await?;
        if !visible || !enabled {
            return Ok(json!({"valid":false,"error_code":"INVITATION_CODE_DISABLED"}));
        }
        let input = body.map_err(|_| Error::BadInput)?.0;
        if input.code.is_empty() {
            return Err(Error::BadInput);
        }
        let now =
            chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_micros();
        let usable = sqlx::query_scalar::<_,bool>("SELECT type='invitation' AND status='unused' AND (expires_us IS NULL OR expires_us>?) FROM redeem_codes WHERE code=?")
            .bind(now).bind(input.code).fetch_optional(&mut *tx).await;
        Ok(match usable {
            Ok(Some(true)) => json!({"valid":true}),
            Ok(Some(false)) => json!({"valid":false,"error_code":"INVITATION_CODE_INVALID"}),
            Ok(None) | Err(_) => json!({"valid":false,"error_code":"INVITATION_CODE_NOT_FOUND"}),
        })
    }
}

pub(super) async fn validate(
    State(store): State<Store>,
    body: Result<Json<Input>, JsonRejection>,
) -> Result<Json<Value>, Error> {
    Ok(success(store.invitation_preview(body).await?))
}
