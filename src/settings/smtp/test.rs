use crate::{Store, auth::Admin, settings::Error};
use axum::{
    Json,
    extract::{State, rejection::JsonRejection},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use chacha20poly1305::{
    XNonce,
    aead::{Aead, Payload},
};
use lettre::transport::smtp::{
    authentication::{Credentials, Mechanism},
    client::{AsyncSmtpConnection, TlsParameters},
    extension::ClientId,
};
use serde::Deserialize;
use serde_json::json;
use std::{error::Error as StdError, time::Duration};
use zeroize::Zeroizing;

#[derive(Deserialize, Default)]
pub(in crate::settings) struct Input {
    smtp_host: Option<String>,
    smtp_port: Option<i64>,
    smtp_username: Option<String>,
    smtp_password: Option<String>,
    smtp_use_tls: Option<bool>,
}
#[derive(sqlx::FromRow, Default)]
struct Saved {
    from_email: String,
    from_name: String,
    host: String,
    port: i64,
    username: String,
    password_envelope: Option<Vec<u8>>,
    use_tls: bool,
}

fn bad(message: &str) -> Response {
    (
        StatusCode::BAD_REQUEST,
        Json(json!({"code":400,"message":message})),
    )
        .into_response()
}

fn plaintext_header(err: &lettre::transport::smtp::Error) -> bool {
    let mut cause = err.source();
    while let Some(e) = cause {
        let tls = e.downcast_ref::<rustls::Error>().or_else(|| {
            e.downcast_ref::<std::io::Error>()?
                .get_ref()?
                .downcast_ref::<rustls::Error>()
        });
        if matches!(
            tls,
            Some(rustls::Error::InvalidMessage(
                rustls::InvalidMessage::InvalidContentType
                    | rustls::InvalidMessage::UnknownProtocolVersion
                    | rustls::InvalidMessage::MessageTooLarge
            ))
        ) {
            return true;
        }
        cause = e.source();
    }
    false
}

async fn authenticate(
    host: &str,
    port: u16,
    use_tls: bool,
    credentials: &Credentials,
) -> Result<AsyncSmtpConnection, &'static str> {
    let hello = ClientId::Domain("localhost".into());
    let tls = TlsParameters::new(host.to_owned()).map_err(|_| "invalid TLS configuration")?;
    let dial = |tls| {
        AsyncSmtpConnection::connect_tokio1(
            (host, port),
            Some(Duration::from_secs(10)),
            &hello,
            tls,
            None,
        )
    };
    let mut conn = if use_tls {
        match dial(Some(tls.clone())).await {
            Ok(c) => c,
            Err(e) if plaintext_header(&e) => dial(None).await.map_err(|_| "smtp dial failed")?,
            Err(_) => return Err("TLS connection failed"),
        }
    } else {
        dial(None).await.map_err(|_| "smtp dial failed")?
    };
    if conn.can_starttls() {
        conn.starttls(tls, &hello)
            .await
            .map_err(|_| "STARTTLS failed")?;
    }
    if !conn.is_encrypted() {
        if use_tls {
            return Err("smtp server does not support STARTTLS");
        }
        if !matches!(host, "localhost" | "127.0.0.1" | "::1") {
            return Err("smtp authentication failed: unencrypted connection");
        }
    }
    conn.auth(&[Mechanism::Plain], credentials)
        .await
        .map_err(|_| "smtp authentication failed")?;
    Ok(conn)
}

pub(in crate::settings) async fn handle(
    _: Admin,
    State(store): State<Store>,
    body: Result<Json<Input>, JsonRejection>,
) -> Result<Response, Error> {
    let Json(input) = body.map_err(|_| Error::BadInput)?;
    run(store, input, None).await
}

#[derive(Deserialize)]
pub(in crate::settings) struct TestMail {
    email: String,
    smtp_from_email: Option<String>,
    smtp_from_name: Option<String>,
    #[serde(flatten)]
    connection: Input,
}

pub(in crate::settings) async fn send(
    _: Admin,
    State(store): State<Store>,
    body: Result<Json<TestMail>, JsonRejection>,
) -> Result<Response, Error> {
    let Json(mail) = body.map_err(|_| Error::BadInput)?;
    if !email_address::EmailAddress::is_valid(&mail.email) || mail.email.contains(['\r', '\n']) {
        return Err(Error::BadInput);
    }
    run(
        store,
        mail.connection,
        Some(Mail {
            recipient: mail.email,
            from: mail.smtp_from_email,
            name: mail.smtp_from_name,
            content: Content::Test,
        }),
    )
    .await
}

struct Mail {
    recipient: String,
    from: Option<String>,
    name: Option<String>,
    content: Content,
}

enum Content {
    Prepared {
        subject: String,
        html: String,
    },
    Test,
    Quota {
        chinese: bool,
        fields: Box<super::quota::Fields>,
    },
    Reset {
        chinese: bool,
        url: Zeroizing<String>,
    },
    Verification {
        chinese: bool,
        code: crate::DeliveryCode,
    },
}

pub(super) async fn deliver_quota(
    store: &Store,
    recipient: String,
    chinese: bool,
    fields: super::quota::Fields,
) -> Result<(), &'static str> {
    deliver(
        store,
        recipient,
        Content::Quota {
            chinese,
            fields: Box::new(fields),
        },
    )
    .await
}

pub(crate) async fn deliver_code(
    store: &Store,
    recipient: String,
    chinese: bool,
    code: crate::DeliveryCode,
) -> Result<(), &'static str> {
    deliver(store, recipient, Content::Verification { chinese, code }).await
}

pub(crate) async fn deliver_prepared(
    store: &Store,
    recipient: String,
    subject: String,
    html: String,
) -> Result<(), &'static str> {
    deliver(store, recipient, Content::Prepared { subject, html }).await
}

pub(crate) async fn deliver_reset(
    store: &Store,
    recipient: String,
    chinese: bool,
    url: String,
) -> Result<(), &'static str> {
    deliver(
        store,
        recipient,
        Content::Reset {
            chinese,
            url: Zeroizing::new(url),
        },
    )
    .await
}

async fn deliver(store: &Store, recipient: String, content: Content) -> Result<(), &'static str> {
    let mail = Mail {
        recipient,
        from: None,
        name: None,
        content,
    };
    perform(store, Input::default(), Some(mail))
        .await
        .map_err(|_| "SMTP configuration unavailable")??;
    Ok(())
}

async fn run(store: Store, input: Input, mail: Option<Mail>) -> Result<Response, Error> {
    let prefix = if mail.is_some() {
        "Failed to send test email"
    } else {
        "SMTP connection test failed"
    };
    use crate::system_tests::{Outcome, Purpose, Request};
    let ticket = Request::new(if mail.is_some() {
        Purpose::Email
    } else {
        Purpose::Smtp
    })
    .start(&store)
    .await?;
    let result = perform(&store, input, mail).await;
    ticket
        .finish(&store, Outcome::from_success(matches!(&result, Ok(Ok(_)))))
        .await?;
    Ok(match result? {
        Ok(success) => {
            Json(json!({"code":0,"message":"success","data":{"message":success}})).into_response()
        }
        Err("SMTP host is required") => bad("SMTP host is required"),
        Err(reason) => bad(&format!("{prefix}: {reason}")),
    })
}

async fn perform(
    store: &Store,
    input: Input,
    mail: Option<Mail>,
) -> Result<Result<&'static str, &'static str>, Error> {
    let saved:Saved=sqlx::query_as("SELECT host,port,username,password_envelope,use_tls,from_email,from_name FROM smtp_settings WHERE singleton=1 AND trim(host)<>''")
        .fetch_optional(&store.0).await?.unwrap_or_default();
    let choose = |requested: Option<String>, saved: String| {
        requested
            .filter(|v| !v.trim().is_empty())
            .unwrap_or(saved)
            .trim()
            .to_owned()
    };
    let host = choose(input.smtp_host, saved.host);
    if host.is_empty() {
        return Ok(Err("SMTP host is required"));
    }
    let port = input
        .smtp_port
        .filter(|p| *p > 0)
        .unwrap_or(if saved.port > 0 { saved.port } else { 587 });
    let Ok(port) = u16::try_from(port) else {
        return Ok(Err("invalid port"));
    };
    let message = if let Some(mail) = mail {
        let site: String =
            sqlx::query_scalar("SELECT site_name FROM panel_settings WHERE singleton=1")
                .fetch_one(&store.0)
                .await?;
        let (subject, html) = match &mail.content {
            Content::Prepared { subject, html } => (subject.clone(), html.clone()),
            Content::Test => (
                format!("[{}] Test Email", site.replace(['\r', '\n'], " ")),
                include_str!("test_email.html")
                    .replace("{{site_name}}", &super::verification::escape(&site)),
            ),
            content => {
                use super::verification::MailTemplate;
                let (event, chinese, template) = match content {
                    Content::Quota { chinese, fields } => {
                        ("account.quota_alert", *chinese, MailTemplate::Quota(fields))
                    }
                    Content::Verification { chinese, code } => (
                        "auth.verify_code",
                        *chinese,
                        MailTemplate::Verification(code.for_delivery()),
                    ),
                    Content::Reset { chinese, url } => {
                        ("auth.password_reset", *chinese, MailTemplate::Reset(url))
                    }
                    Content::Test | Content::Prepared { .. } => unreachable!(),
                };
                let locale = if chinese { "zh" } else { "en" };
                let key = format!("notification_email_template:{event}:{locale}");
                let stored = sqlx::query_scalar::<_, String>(
                    "SELECT value FROM notification_email_templates WHERE name=?",
                )
                .bind(key)
                .fetch_optional(&store.0)
                .await;
                // Upstream also sends the legacy message when template lookup fails.
                match stored {
                    Ok(value) => super::verification::render(
                        value.as_deref(),
                        chinese,
                        &site,
                        &mail.recipient,
                        template,
                    ),
                    Err(_) => super::verification::legacy(&site, template),
                }
            }
        };
        match build_message(
            &mail.recipient,
            &choose(mail.from, saved.from_email),
            &choose(mail.name, saved.from_name),
            subject,
            html,
        ) {
            Ok(message) => Some(message),
            Err(reason) => return Ok(Err(reason)),
        }
    } else {
        None
    };
    let username = choose(input.smtp_username, saved.username);
    let password = match input.smtp_password.filter(|p| !p.trim().is_empty()) {
        Some(p) => Zeroizing::new(p),
        None => match saved.password_envelope {
            Some(blob) => {
                let (nonce, ciphertext) = blob.split_at_checked(24).ok_or(Error::Unavailable)?;
                let clear = store
                    .1
                    .smtp
                    .decrypt(
                        XNonce::from_slice(nonce),
                        Payload {
                            aad: b"smtp_password",
                            msg: ciphertext,
                        },
                    )
                    .map_err(|_| Error::Unavailable)?;
                Zeroizing::new(String::from_utf8(clear).map_err(|_| Error::Unavailable)?)
            }
            None => Zeroizing::new(String::new()),
        },
    };
    let credentials = Credentials::new(username, password.trim().to_owned());
    let probe = authenticate(
        &host,
        port,
        input.smtp_use_tls.unwrap_or(saved.use_tls),
        &credentials,
    );
    match tokio::time::timeout(Duration::from_secs(30), probe).await {
        Ok(Ok(mut conn)) => {
            let success = if let Some(message) = message {
                match tokio::time::timeout(
                    Duration::from_secs(20),
                    conn.send(message.envelope(), &message.formatted()),
                )
                .await
                {
                    Ok(Ok(_)) => "Test email sent successfully",
                    Ok(Err(_)) => return Ok(Err("SMTP message rejected")),
                    Err(_) => return Ok(Err("timeout")),
                }
            } else {
                "SMTP connection successful"
            };
            let _ = tokio::time::timeout(Duration::from_secs(20), conn.quit()).await;
            Ok(Ok(success))
        }
        Ok(Err(message)) => Ok(Err(message)),
        Err(_) => Ok(Err("timeout")),
    }
}

fn build_message(
    recipient: &str,
    from: &str,
    name: &str,
    subject: String,
    html: String,
) -> Result<lettre::Message, &'static str> {
    use lettre::message::{
        Mailbox,
        header::{ContentTransferEncoding, ContentType},
    };
    if from.contains(['\n', '\r']) {
        return Err("invalid SMTP from address: contains a line break");
    }
    let mut sender: Mailbox = from.parse().map_err(|_| "invalid SMTP from address")?;
    if !name.is_empty() {
        sender.name = Some(name.replace(['\r', '\n'], " "));
    }
    let domain = sender.email.domain();
    let id = format!("<{}@{domain}>", uuid::Uuid::now_v7().simple());
    lettre::Message::builder()
        .from(sender)
        .to(recipient
            .parse()
            .map_err(|_| "invalid SMTP recipient address")?)
        .subject(subject)
        .message_id(Some(id))
        .header(ContentType::TEXT_HTML)
        .header(ContentTransferEncoding::QuotedPrintable)
        .body(html)
        .map_err(|_| "could not build test email")
}
