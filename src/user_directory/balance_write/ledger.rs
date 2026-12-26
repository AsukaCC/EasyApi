use super::super::{Error, Result};
use super::one;
use crate::wallet::{Amount, Balances, consume_grants};
use sqlx::SqliteConnection;

pub(super) struct Command<'a> {
    pub id: &'a str,
    pub actor: &'a str,
    pub source: &'a str,
    pub notes: &'a str,
    pub now: i64,
}
type Buckets = (Amount, Amount); // recharge, bonus
fn sub(a: Amount, b: Amount) -> Result<Amount> {
    a.stored_sub(b).ok_or(Error::BatchWrite)
}
fn add(a: Amount, b: Amount) -> Result<Amount> {
    sub(a, sub(Amount::default(), b)?)
}
fn delta(a: Buckets, b: Buckets) -> Result<Amount> {
    add(sub(b.0, a.0)?, sub(b.1, a.1)?)
}
impl Command<'_> {
    pub(super) async fn apply(
        &self,
        db: &mut SqliteConnection,
        op: &str,
        kind: &str,
        amount: Amount,
        reward: Amount,
    ) -> Result<String> {
        let w: Balances = sqlx::query_as("SELECT * FROM wallet_balances WHERE user_id=?")
            .bind(self.id)
            .fetch_one(&mut *db)
            .await?;
        let [r, b, ..] = w.amounts().ok_or(Error::Data)?;
        let initial = (r, b);
        let zero = Amount::default();
        let (mut after, action) = match op {
            "add" if kind == "bonus" => {
                self.grant(db, amount).await?;
                ((r, add(b, amount)?), "credit")
            }
            "add" => ((add(r, amount)?, b), "credit"),
            "subtract" => {
                let mut available = r;
                available.add(b).ok_or(Error::Data)?;
                if available < amount {
                    return Err(Error::Protected(
                        "INSUFFICIENT_BALANCE",
                        "insufficient balance",
                    ));
                }
                let take = consume_grants(db, self.id, amount.min(b.max(zero)), self.now)
                    .await
                    .map_err(|_| Error::BatchWrite)?;
                ((sub(r, sub(amount, take)?)?, sub(b, take)?), "debit")
            }
            "set" => {
                self.reverse_grants(db).await?;
                if kind == "bonus" {
                    if amount > zero {
                        self.grant(db, amount).await?;
                    }
                    ((zero, amount), "adjust")
                } else {
                    ((amount, zero), "adjust")
                }
            }
            _ => return Err(Error::BadUpdate),
        };
        let event_id = self.event(db, action, initial, after, self.now).await?;
        if reward > zero {
            let next = (after.0, add(after.1, reward)?);
            self.grant(db, reward).await?;
            self.event(db, "credit", after, next, self.now).await?;
            after = next;
        }
        let changed = sqlx::query(
            "UPDATE wallet_balances SET recharge_balance=?,bonus_balance=? WHERE user_id=?",
        )
        .bind(after.0.text())
        .bind(after.1.text())
        .bind(self.id)
        .execute(&mut *db)
        .await?;
        one(changed)?;
        one(sqlx::query("UPDATE users SET updated_at=? WHERE id=?")
            .bind(super::super::rows::stamp(self.now)?)
            .bind(self.id)
            .execute(&mut *db)
            .await?)?;
        let net = delta(initial, after)?;
        if net != zero {
            let mut code = [0u8; 16];
            getrandom::fill(&mut code).map_err(|_| Error::BatchWrite)?;
            one(sqlx::query("INSERT INTO admin_balance_adjustments(id,source_id,code,user_id,value,notes,created_at_us) VALUES(?,?,?,?,?,?,?)").bind(uuid::Uuid::now_v7().to_string()).bind(self.source).bind(hex::encode(code)).bind(self.id).bind(net.text()).bind(self.notes).bind(self.now).execute(db).await?)?;
        }
        Ok(event_id)
    }
    async fn event(
        &self,
        db: &mut SqliteConnection,
        action: &str,
        before: Buckets,
        after: Buckets,
        time: i64,
    ) -> Result<String> {
        let id = uuid::Uuid::now_v7().to_string();
        one(sqlx::query("INSERT INTO admin_wallet_events(id,user_id,actor_id,action,amount,recharge_amount,bonus_amount,recharge_before,recharge_after,bonus_before,bonus_after,source_id,notes,created_at_us) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?)").bind(&id).bind(self.id).bind(self.actor).bind(action).bind(delta(before,after)?.text()).bind(sub(after.0,before.0)?.text()).bind(sub(after.1,before.1)?.text()).bind(before.0.text()).bind(after.0.text()).bind(before.1.text()).bind(after.1.text()).bind(self.source).bind(self.notes.trim()).bind(time).execute(db).await?)?;
        Ok(id)
    }
    async fn grant(&self, db: &mut SqliteConnection, amount: Amount) -> Result<()> {
        one(sqlx::query("INSERT INTO wallet_bonus_grants(id,user_id,original_amount,remaining_amount,source_type,source_id,status,created_at_us,updated_at_us) VALUES(?,?,?,?,'admin_adjustment',?,'active',?,?)").bind(uuid::Uuid::now_v7().to_string()).bind(self.id).bind(amount.text()).bind(amount.text()).bind(self.source).bind(self.now).bind(self.now).execute(db).await?)
    }
    async fn reverse_grants(&self, db: &mut SqliteConnection) -> Result<()> {
        loop {
            let rows:Vec<(String,String,String,String)>=sqlx::query_as("SELECT id,remaining_amount,reversed_amount,frozen_amount FROM wallet_bonus_grants WHERE user_id=? AND remaining_amount<>'0.00000000' ORDER BY created_at_us,id LIMIT 64").bind(self.id).fetch_all(&mut *db).await?;
            if rows.is_empty() {
                return Ok(());
            }
            let parse = |s: &str| {
                Amount::canonical(s)
                    .filter(|v| *v >= Amount::default())
                    .ok_or(Error::Data)
            };
            for (id, left, reversed, frozen) in rows {
                let total = add(parse(&left)?, parse(&reversed)?)?;
                let status = if parse(&frozen)? > Amount::default() {
                    "held_adjusted"
                } else {
                    "adjusted"
                };
                one(sqlx::query("UPDATE wallet_bonus_grants SET remaining_amount='0.00000000',reversed_amount=?,status=?,updated_at_us=? WHERE id=?").bind(total.text()).bind(status).bind(self.now).bind(id).execute(&mut *db).await?)?;
            }
        }
    }
}
