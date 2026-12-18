use super::*;

#[tokio::test]
async fn rejected_mail_is_retried_after_restart_using_saved_locale_and_template() {
    use sha2::{Digest, Sha256};
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state");
    let store = Store::open(&path).await.unwrap();
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    sqlx::query("UPDATE smtp_settings SET host='127.0.0.1',port=?,username='tester',from_email='sender@example.test' WHERE singleton=1")
        .bind(i64::from(listener.local_addr().unwrap().port())).execute(&store.0).await.unwrap();
    sqlx::query("INSERT INTO account_quota_alerts(account_id,account_name,platform,dimension,reminder_day,recipient,recipient_key,used,quota_limit,threshold,percentage)
        VALUES('1','A<&','sandbox','weekly','2026-01-01','A@example.test','a@example.test','8.00000000','10.00000000','2.00000000',0)")
        .execute(&store.0).await.unwrap();
    sqlx::query("INSERT INTO notification_email_locales(name,value) VALUES(?,'zh-CN')")
        .bind(format!(
            "notification_email_locale:email:{}",
            hex::encode(Sha256::digest(b"a@example.test"))
        ))
        .execute(&store.0)
        .await
        .unwrap();
    sqlx::query("INSERT INTO notification_email_templates(name,value) VALUES('notification_email_template:account.quota_alert:zh',?)")
        .bind(serde_json::json!({"subject":"Quota for {{recipient_name}}","html":"{{account_name}} remaining {{quota_remaining}} threshold {{quota_threshold}}"}).to_string()).execute(&store.0).await.unwrap();
    let server = tokio::spawn(async move {
        for success in [false, true] {
            let (stream, _) = listener.accept().await.unwrap();
            let (r, mut w) = stream.into_split();
            let mut lines = BufReader::new(r).lines();
            w.write_all(b"220 test ready\r\n").await.unwrap();
            for (prefix, reply) in [
                ("EHLO ", "250-test\r\n250 AUTH PLAIN\r\n"),
                ("AUTH PLAIN ", "235 accepted\r\n"),
                ("MAIL FROM:<sender@example.test>", "250 ok\r\n"),
                ("RCPT TO:<A@example.test>", "250 ok\r\n"),
                ("DATA", "354 continue\r\n"),
            ] {
                assert!(
                    lines
                        .next_line()
                        .await
                        .unwrap()
                        .unwrap()
                        .starts_with(prefix)
                );
                w.write_all(reply.as_bytes()).await.unwrap();
            }
            let mut mail = String::new();
            loop {
                let line = lines.next_line().await.unwrap().unwrap();
                if line == "." {
                    break;
                }
                mail.push_str(&line);
                mail.push('\n');
            }
            assert!(mail.contains("Subject: Quota for A"));
            assert!(
                mail.replace("=\n", "")
                    .contains("A&lt;&amp; remaining 2.00 threshold $2.00")
            );
            if success {
                w.write_all(b"250 accepted\r\n").await.unwrap();
                assert_eq!(lines.next_line().await.unwrap().as_deref(), Some("QUIT"));
                w.write_all(b"221 bye\r\n").await.unwrap();
            } else {
                w.write_all(b"451 retry later\r\n").await.unwrap();
            }
        }
    });
    for success in [false, true] {
        let reopened = Store::open(&path).await.unwrap();
        let worker = tokio::spawn(async move { run_quota_alerts(&reopened).await });
        tokio::time::timeout(Duration::from_secs(10),async {
            loop {
                let (attempts,next,done):(i64,i64,bool) = sqlx::query_as("SELECT attempts,ready_at-unixepoch(),delivered_at IS NOT NULL FROM account_quota_alerts").fetch_one(&store.0).await.unwrap();
                if success && done {
                    assert_eq!(attempts,2);
                    break;
                }
                if !success && attempts==1 && (1..=30).contains(&next) && !done {break}
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        }).await.unwrap();
        worker.abort();
        assert!(worker.await.unwrap_err().is_cancelled());
        if !success {
            sqlx::query("UPDATE account_quota_alerts SET ready_at=unixepoch()")
                .execute(&store.0)
                .await
                .unwrap();
        }
    }
    server.await.unwrap();
}

#[tokio::test]
async fn claims_survive_restart_and_stale_acknowledgements() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state");
    let store = Store::open(&path).await.unwrap();
    for id in 1..=2 {
        sqlx::query("INSERT INTO account_quota_alerts(account_id,account_name,platform,dimension,reminder_day,recipient,recipient_key,used,quota_limit,threshold,percentage) VALUES(?,'A<&','sandbox','daily','2026-01-01','a@example.test','a@example.test','10.12345678','9.00000000','20.00000000',1)")
            .bind(id.to_string()).execute(&store.0).await.unwrap();
    }
    let (a, b) = tokio::join!(claim(&store), claim(&store));
    let a = a.unwrap().unwrap();
    let b = b.unwrap().unwrap();
    assert_ne!(a.id, b.id);
    let fields = a.fields().unwrap();
    use super::super::verification::{MailTemplate, render};
    for (zh, subject) in [
        (true, "[Site] 账号限额告警 - A<&"),
        (false, "[Site] Account quota alert - A<&"),
    ] {
        let (actual, html) = render(None, zh, "Site", &a.recipient, MailTemplate::Quota(&fields));
        assert_eq!(actual, subject);
        for value in [
            "A&lt;&amp;",
            "10.12 / 9.00",
            "0.00",
            "20%",
            "日限额 / Daily",
        ] {
            assert!(html.contains(value));
        }
    }
    finish(&store, &a, false).await.unwrap();
    finish(&store, &b, true).await.unwrap();
    drop(store);
    let store = Store::open(&path).await.unwrap();
    assert!(claim(&store).await.unwrap().is_none());
    sqlx::query("UPDATE account_quota_alerts SET ready_at=0 WHERE id=?")
        .bind(a.id)
        .execute(&store.0)
        .await
        .unwrap();
    let retry = claim(&store).await.unwrap().unwrap();
    assert_eq!(retry.id, a.id);
    finish(&store, &a, true).await.unwrap();
    let delivered: Option<i64> =
        sqlx::query_scalar("SELECT delivered_at FROM account_quota_alerts WHERE id=?")
            .bind(a.id)
            .fetch_one(&store.0)
            .await
            .unwrap();
    assert!(delivered.is_none());
    finish(&store, &retry, true).await.unwrap();
    assert!(claim(&store).await.unwrap().is_none());
}
