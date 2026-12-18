use super::{
    Amount, Balances, HoldSettlement, consume_grants,
    subscription_settlement::{Allocation, settle_grants},
};
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use sqlx::SqliteConnection;

pub(crate) struct ImportedSubscriptionPayment<'a> {
    pub owner: &'a str,
    pub order: &'a str,
    pub hold: &'a str,
    pub source: &'a str,
    pub amount: Amount,
    pub recharge: Amount,
    pub bonus: Amount,
    pub wallet_only: bool,
    pub late_debit_audit: bool,
}

pub(crate) enum SubscriptionWalletResult {
    Captured,
    Released,
    LateDebit(Amount),
}

impl ImportedSubscriptionPayment<'_> {
    /// Runs inside the fulfillment savepoint. A late debit returns the overdraft
    /// shown in the upstream recovery audit, including on a replay.
    pub async fn settle(
        &self,
        db: &mut SqliteConnection,
        action: HoldSettlement,
    ) -> Result<SubscriptionWalletResult> {
        use SubscriptionWalletResult::{Captured, LateDebit, Released};
        let release = action == HoldSettlement::Release;
        ensure!(
            !release || self.wallet_only,
            "only wallet-only failed orders release their hold"
        );
        let status: String = sqlx::query_scalar(
            "SELECT c.status FROM current_order_wallet_holds c JOIN legacy_wallet_holds h USING(id)
             WHERE c.id=? AND c.user_id=? AND c.purpose='subscription_order' AND c.reference_id=?
             AND c.amount=? AND c.recharge_amount=? AND c.bonus_amount=?
             AND h.refunded_amount='0.00000000' AND h.refunded_recharge_amount='0.00000000' AND h.refunded_bonus_amount='0.00000000'")
            .bind(self.hold).bind(self.owner).bind(self.order).bind(self.amount.text()).bind(self.recharge.text())
            .bind(self.bonus.text()).fetch_optional(&mut *db).await?.context("conflicting subscription hold")?;
        if status == "captured" {
            return Ok(Captured);
        }
        if status == "released" && self.wallet_only {
            return Ok(Released);
        }
        let late = status == "released" && !self.wallet_only;
        ensure!(
            late || status == "held",
            "subscription hold cannot be captured"
        );
        let proven:bool=sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM legacy_hold_manifest
             JOIN legacy_grant_manifest USING(singleton,source_id)
             JOIN legacy_wallet_history_manifest w USING(singleton,source_id)
             JOIN legacy_point_manifest p USING(singleton,source_id)
             WHERE source_id=? AND w.records=p.records AND w.records=(SELECT count(*) FROM legacy_wallet_idempotency))
             AND EXISTS(SELECT 1 FROM legacy_hold_openings WHERE user_id=?2 AND (?3 OR matches_opening))
             AND EXISTS(SELECT 1 FROM legacy_grant_openings WHERE user_id=?2 AND (?3 OR matches_opening))")
            .bind(self.source).bind(self.owner).bind(late).fetch_one(&mut *db).await?;
        ensure!(proven, "uncertified wallet opening");
        let wallet: Balances = sqlx::query_as("SELECT * FROM wallet_balances WHERE user_id=?")
            .bind(self.owner)
            .fetch_one(&mut *db)
            .await?;
        let [
            mut recharge,
            mut bonus,
            mut frozen_recharge,
            mut frozen_bonus,
            _,
        ] = wallet.amounts().context("invalid wallet buckets")?;
        let kind = if late { "debit" } else { action.action() };
        let signed = if release {
            self.amount
        } else {
            negative(self.amount)?
        };
        if release {
            self.historical_effect(db, "capture", negative(self.amount)?)
                .await?;
        }
        if self.historical_effect(db, kind, signed).await? {
            return Ok(LateDebit(overdraft(recharge, bonus)?));
        }
        let prior: Option<bool>=sqlx::query_scalar(
            "SELECT order_id=? AND hold_id=? AND amount=? AND action=? FROM imported_subscription_wallet_events WHERE order_id=? OR hold_id=?")
            .bind(self.order).bind(self.hold).bind(signed.text()).bind(kind).bind(self.order).bind(self.hold)
            .fetch_optional(&mut *db).await?;
        if let Some(matches) = prior {
            ensure!(late && matches, "conflicting wallet settlement");
            return Ok(LateDebit(overdraft(recharge, bonus)?));
        }
        ensure!(
            !self.late_debit_audit,
            "late payment audit has no matching wallet transaction"
        );
        let now = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now());
        let us = now.timestamp_micros();
        let (charged_recharge, charged_bonus) = if late {
            let used =
                consume_grants(db, self.owner, self.amount.min(bonus.positive()), us).await?;
            let base = self.amount.stored_sub(used).context("invalid late debit")?;
            recharge = recharge.stored_sub(base).context("recharge overflow")?;
            bonus = bonus.stored_sub(used).context("bonus overflow")?;
            (base, used)
        } else {
            ensure!(
                frozen_recharge >= self.recharge && frozen_bonus >= self.bonus,
                "missing frozen funds"
            );
            let invalid: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM legacy_hold_allocations a
                LEFT JOIN legacy_hold_grant_differences d ON d.grant_id=a.bonus_grant_id
                WHERE hold_id=? AND (refunded_amount<>'0.00000000' OR d.grant_id IS NOT NULL))",
            )
            .bind(self.hold)
            .fetch_one(&mut *db)
            .await?;
            ensure!(!invalid, "conflicting hold allocations");
            let allocations:Vec<Allocation>=sqlx::query_as("SELECT g.id,g.user_id,a.amount,g.remaining_amount,g.spent_amount,g.frozen_amount,g.status
                FROM legacy_hold_allocations a JOIN wallet_bonus_grants g ON g.id=a.bonus_grant_id WHERE a.hold_id=? ORDER BY g.id")
                .bind(self.hold).fetch_all(&mut *db).await?;
            settle_grants(db, allocations, self.owner, self.bonus.units(), action, us).await?;
            frozen_recharge = frozen_recharge
                .stored_sub(self.recharge)
                .context("invalid frozen recharge")?;
            frozen_bonus = frozen_bonus
                .stored_sub(self.bonus)
                .context("invalid frozen bonus")?;
            if release {
                recharge = Amount::from_units(recharge.units() + self.recharge.units())
                    .context("recharge overflow")?;
                bonus = Amount::from_units(bonus.units() + self.bonus.units())
                    .context("bonus overflow")?;
            }
            (self.recharge, self.bonus)
        };
        sqlx::query("UPDATE wallet_balances SET recharge_balance=?,bonus_balance=?,frozen_recharge_balance=?,frozen_bonus_balance=? WHERE user_id=?")
            .bind(recharge.text()).bind(bonus.text()).bind(frozen_recharge.text()).bind(frozen_bonus.text()).bind(self.owner).execute(&mut *db).await?;
        sqlx::query("UPDATE users SET updated_at=? WHERE id=?")
            .bind(now.to_rfc3339())
            .bind(self.owner)
            .execute(&mut *db)
            .await?;
        let signed_bucket = |value| if release { Ok(value) } else { negative(value) };
        sqlx::query("INSERT INTO imported_subscription_wallet_events(id,order_id,hold_id,action,amount,recharge_amount,bonus_amount,recharge_before,recharge_after,bonus_before,bonus_after,created_at_us)
            VALUES(?,?,?,?,?,?,?,?,?,?,?,?)")
            .bind(uuid::Uuid::now_v7().to_string()).bind(self.order).bind(self.hold).bind(kind).bind(signed.text())
            .bind(signed_bucket(charged_recharge)?.text()).bind(signed_bucket(charged_bonus)?.text())
            .bind(&wallet.recharge_balance).bind(recharge.text()).bind(&wallet.bonus_balance).bind(bonus.text())
            .bind(us).execute(db).await?;
        if late {
            Ok(LateDebit(overdraft(recharge, bonus)?))
        } else if release {
            Ok(Released)
        } else {
            Ok(Captured)
        }
    }

    async fn historical_effect(
        &self,
        db: &mut SqliteConnection,
        kind: &str,
        signed: Amount,
    ) -> Result<bool> {
        let (prefix, source_type) = match kind {
            "debit" => (
                "wallet-subscription-late-debit",
                "subscription_late_payment",
            ),
            "release" => ("wallet-subscription-failed-release", "subscription_order"),
            _ => ("wallet-subscription-capture", "subscription_order"),
        };
        let digest = Sha256::digest(format!("{prefix}:{}", self.order));
        // Both the expected key and the order reference can identify a conflicting
        // source transaction. The two indexed lookups must agree on at most one.
        let rows = sqlx::query_as::<_, HistoricalEffect>(
            "WITH candidates(id) AS (
               SELECT transaction_id FROM legacy_wallet_idempotency WHERE digest=?1
               UNION SELECT h.id FROM legacy_wallet_history h JOIN legacy_point_details p USING(id)
                 WHERE h.source_id=?3 AND h.action=?4 AND p.source_type=?6)
             SELECT coalesce(k.digest=?1 AND h.user_id=?2 AND h.source_id=?3 AND h.action=?4 AND h.amount=?5 AND p.source_type=?6,0) AS matches,
                    p.recharge_amount,p.bonus_amount
             FROM candidates c LEFT JOIN legacy_wallet_history h USING(id)
             LEFT JOIN legacy_point_details p USING(id) LEFT JOIN legacy_wallet_idempotency k ON k.transaction_id=c.id LIMIT 2")
            .bind(&digest[..]).bind(self.owner).bind(self.order).bind(kind).bind(signed.text())
            .bind(source_type).fetch_all(db).await?;
        if rows.is_empty() {
            return Ok(false);
        }
        ensure!(
            kind == "debit" && rows.len() == 1 && rows[0].matches,
            "historical subscription wallet conflict"
        );
        let recharge =
            Amount::canonical(&rows[0].recharge_amount).context("invalid historical principal")?;
        let bonus = Amount::canonical(&rows[0].bonus_amount).context("invalid historical bonus")?;
        ensure!(
            recharge <= Amount::default()
                && bonus <= Amount::default()
                && recharge.units() + bonus.units() == signed.units(),
            "invalid historical debit split"
        );
        Ok(true)
    }
}

#[derive(sqlx::FromRow)]
struct HistoricalEffect {
    matches: bool,
    recharge_amount: String,
    bonus_amount: String,
}

fn negative(value: Amount) -> Result<Amount> {
    Amount::default()
        .stored_sub(value)
        .context("invalid wallet amount")
}

fn overdraft(recharge: Amount, bonus: Amount) -> Result<Amount> {
    Ok(Amount::from_units(recharge.units() + bonus.units())
        .context("invalid wallet net balance")?
        .debt())
}
