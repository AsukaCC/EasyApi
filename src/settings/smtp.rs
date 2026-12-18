use super::{Changes, Error};
use crate::Store;
use chacha20poly1305::{
    XNonce,
    aead::{Aead, Payload},
};
use serde::Serialize;
use sqlx::SqliteConnection;
pub(super) mod quota;
pub(super) mod test;
mod verification;
pub(super) use verification::PLACEHOLDER;
pub(super) use verification::escape;
pub(crate) use verification::expiry_message;

#[derive(Serialize, sqlx::FromRow)]
pub(super) struct Admin {
    smtp_host: String,
    smtp_port: i64,
    smtp_username: String,
    smtp_from_email: String,
    smtp_from_name: String,
    smtp_use_tls: bool,
    smtp_password_configured: bool,
}

pub(super) async fn read(db: &mut SqliteConnection) -> Result<Admin, Error> {
    Ok(sqlx::query_as("SELECT host AS smtp_host,port AS smtp_port,username AS smtp_username,
        from_email AS smtp_from_email,from_name AS smtp_from_name,use_tls AS smtp_use_tls,
        password_envelope IS NOT NULL AS smtp_password_configured FROM smtp_settings WHERE singleton=1").fetch_one(db).await?)
}

pub(super) async fn save(
    store: &Store,
    db: &mut SqliteConnection,
    changes: &Changes,
    before: &Admin,
) -> Result<Vec<&'static str>, Error> {
    let clean = |value: &Option<String>| value.as_deref().unwrap_or("").trim().to_owned();
    let host = clean(&changes.smtp_host);
    let mut fields = Vec::new();
    if !host.is_empty() || before.smtp_host.is_empty() {
        let port = changes.smtp_port.filter(|p| *p > 0).unwrap_or(587);
        let username = clean(&changes.smtp_username);
        let from = clean(&changes.smtp_from_email);
        let name = clean(&changes.smtp_from_name);
        let tls = changes.smtp_use_tls.unwrap_or(false);
        for (field, changed) in [
            ("smtp_host", host != before.smtp_host),
            ("smtp_port", port != before.smtp_port),
            ("smtp_username", username != before.smtp_username),
            ("smtp_from_email", from != before.smtp_from_email),
            ("smtp_from_name", name != before.smtp_from_name),
            ("smtp_use_tls", tls != before.smtp_use_tls),
        ] {
            if changed {
                fields.push(field);
            }
        }
        if !fields.is_empty() {
            sqlx::query("UPDATE smtp_settings SET host=?,port=?,username=?,from_email=?,from_name=?,use_tls=? WHERE singleton=1")
                .bind(host).bind(port).bind(username).bind(from).bind(name).bind(tls).execute(&mut *db).await?;
        }
    }
    if let Some(password) = changes
        .smtp_password
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let envelope = seal_password(store, password)?;
        sqlx::query("UPDATE smtp_settings SET password_envelope=? WHERE singleton=1")
            .bind(envelope)
            .execute(db)
            .await?;
        fields.push("smtp_password");
    }
    Ok(fields)
}

fn seal_password(store: &Store, password: &str) -> Result<Vec<u8>, Error> {
    seal_setting(store, b"smtp_password", password)
}

pub(super) fn open_setting(
    store: &Store,
    aad: &[u8],
    blob: &[u8],
) -> Result<zeroize::Zeroizing<Vec<u8>>, Error> {
    let (nonce, msg) = blob.split_at_checked(24).ok_or(Error::Unavailable)?;
    Ok(zeroize::Zeroizing::new(
        store
            .1
            .smtp
            .decrypt(XNonce::from_slice(nonce), Payload { aad, msg })
            .map_err(|_| Error::Unavailable)?,
    ))
}

pub(super) fn seal_setting(store: &Store, aad: &[u8], value: &str) -> Result<Vec<u8>, Error> {
    let mut nonce = [0; 24];
    getrandom::fill(&mut nonce).map_err(|_| Error::Unavailable)?;
    let mut envelope = nonce.to_vec();
    envelope.extend(
        store
            .1
            .smtp
            .encrypt(
                XNonce::from_slice(&nonce),
                Payload {
                    aad,
                    msg: value.as_bytes(),
                },
            )
            .map_err(|_| Error::Unavailable)?,
    );
    Ok(envelope)
}

#[cfg(feature = "legacy-postgres")]
impl Store {
    pub const SMTP_SETTING_KEYS: [&'static str; 7] = [
        "smtp_host",
        "smtp_port",
        "smtp_username",
        "smtp_password",
        "smtp_from",
        "smtp_from_name",
        "smtp_use_tls",
    ];

    pub async fn import_smtp_settings(
        &self,
        db: &mut SqliteConnection,
        values: &[String; 7],
    ) -> anyhow::Result<()> {
        use anyhow::{anyhow, ensure};
        use zeroize::Zeroizing;
        let [host, port, username, password, from, name, tls] = values;
        let port = port.parse::<i64>().unwrap_or(587);
        let tls = tls == "true";
        let envelope = if password.is_empty() {
            None
        } else {
            Some(
                seal_password(self, password)
                    .map_err(|_| anyhow!("cannot seal imported SMTP password"))?,
            )
        };
        let result=sqlx::query("UPDATE smtp_settings SET host=?,port=?,username=?,password_envelope=?,from_email=?,from_name=?,use_tls=?
             WHERE singleton=1 AND host='' AND port=587 AND username='' AND password_envelope IS NULL AND from_email='' AND from_name='' AND use_tls=0")
            .bind(host).bind(port).bind(username).bind(envelope).bind(from).bind(name).bind(tls).execute(&mut *db).await?;
        ensure!(
            result.rows_affected() == 1,
            "candidate SMTP settings conflict"
        );
        let saved = read(db)
            .await
            .map_err(|_| anyhow!("cannot read imported SMTP settings"))?;
        ensure!(
            saved.smtp_host == *host
                && saved.smtp_port == port
                && saved.smtp_username == *username
                && saved.smtp_from_email == *from
                && saved.smtp_from_name == *name
                && saved.smtp_use_tls == tls
                && saved.smtp_password_configured != password.is_empty(),
            "SMTP settings reconciliation failed"
        );
        if !password.is_empty() {
            let blob: Vec<u8> =
                sqlx::query_scalar("SELECT password_envelope FROM smtp_settings WHERE singleton=1")
                    .fetch_one(db)
                    .await?;
            let (nonce, ciphertext) = blob
                .split_at_checked(24)
                .ok_or_else(|| anyhow!("invalid imported SMTP password envelope"))?;
            let clear = Zeroizing::new(
                self.1
                    .smtp
                    .decrypt(
                        XNonce::from_slice(nonce),
                        Payload {
                            aad: b"smtp_password",
                            msg: ciphertext,
                        },
                    )
                    .map_err(|_| anyhow!("cannot open imported SMTP password"))?,
            );
            ensure!(
                clear.as_slice() == password.as_bytes(),
                "SMTP password reconciliation failed"
            );
        }
        Ok(())
    }
}
