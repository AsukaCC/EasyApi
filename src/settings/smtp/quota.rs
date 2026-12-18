use crate::{Store, wallet::Amount};
use std::time::Duration;

#[cfg(test)]
mod tests;

#[derive(sqlx::FromRow)]
struct Alert {
    id: i64,
    attempts: i64,
    recipient: String,
    account_id: String,
    account_name: String,
    platform: String,
    dimension: String,
    used: String,
    quota_limit: String,
    threshold: String,
    percentage: bool,
}

pub(super) struct Fields {
    account_id: String,
    account_name: String,
    platform: String,
    dimension: &'static str,
    used: String,
    limit: String,
    remaining: String,
    threshold: String,
}

impl Fields {
    pub(super) fn get(&self, key: &str) -> Option<&str> {
        Some(match key {
            "account_id" => &self.account_id,
            "account_name" => &self.account_name,
            "platform" => &self.platform,
            "quota_dimension" => self.dimension,
            "quota_used" => &self.used,
            "quota_limit" => &self.limit,
            "quota_remaining" => &self.remaining,
            "quota_threshold" => &self.threshold,
            _ => return None,
        })
    }
}

impl Alert {
    fn fields(&self) -> Option<Fields> {
        let units = |s: &str| {
            Amount::canonical(s)
                .filter(|v| *v >= Amount::default())
                .map(Amount::units)
        };
        let used = units(&self.used)?;
        let limit = units(&self.quota_limit)?;
        let threshold = units(&self.threshold)?;
        let rounded = |value: i128, step: i128| {
            let whole = value / step;
            let twice_remainder = value % step * 2;
            whole + i128::from(twice_remainder > step || twice_remainder == step && whole % 2 != 0)
        };
        let money = |value| {
            let cents = rounded(value, 1_000_000);
            format!("{}.{:02}", cents / 100, cents % 100)
        };
        Some(Fields {
            account_id: self.account_id.clone(),
            account_name: self.account_name.clone(),
            platform: self.platform.clone(),
            dimension: match self.dimension.as_str() {
                "daily" => "日限额 / Daily",
                "weekly" => "周限额 / Weekly",
                "total" => "总限额 / Total",
                _ => return None,
            },
            used: money(used),
            limit: money(limit),
            remaining: money((limit - used).max(0)),
            threshold: if self.percentage {
                format!("{}%", rounded(threshold, 100_000_000))
            } else {
                format!("${}", money(threshold))
            },
        })
    }
}

async fn claim(store: &Store) -> Result<Option<Alert>, sqlx::Error> {
    sqlx::query_as("UPDATE account_quota_alerts SET ready_at=unixepoch()+120, attempts=attempts+1
        WHERE id=(SELECT id FROM account_quota_alerts WHERE delivered_at IS NULL AND ready_at<=unixepoch() ORDER BY ready_at,id LIMIT 1)
        RETURNING id,attempts,recipient,account_id,account_name,platform,dimension,used,quota_limit,threshold,percentage")
        .fetch_optional(&store.0).await
}

async fn finish(store: &Store, alert: &Alert, delivered: bool) -> Result<(), sqlx::Error> {
    let delay = (30_i64 << (alert.attempts - 1).clamp(0, 7)).min(3600);
    sqlx::query("UPDATE account_quota_alerts SET delivered_at=CASE WHEN ? THEN unixepoch() END,ready_at=unixepoch()+?
        WHERE id=? AND attempts=? AND delivered_at IS NULL")
        .bind(delivered).bind(delay).bind(alert.id).bind(alert.attempts).execute(&store.0).await?;
    Ok(())
}

pub async fn run_quota_alerts(store: &Store) {
    loop {
        match claim(store).await {
            Ok(Some(alert)) => {
                let send = async {
                    let fields = alert.fields().ok_or("invalid quota snapshot")?;
                    let chinese = store.mail_chinese(&alert.recipient).await;
                    super::test::deliver_quota(store, alert.recipient.clone(), chinese, fields)
                        .await
                };
                let delivered = matches!(
                    tokio::time::timeout(Duration::from_secs(90), send).await,
                    Ok(Ok(()))
                );
                if finish(store, &alert, delivered).await.is_ok() {
                    continue;
                }
                eprintln!("Quota alert acknowledgement deferred");
            }
            Err(_) => eprintln!("Quota alert claim deferred"),
            Ok(None) => {}
        }
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
}
