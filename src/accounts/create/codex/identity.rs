use super::item::{Item, fingerprint};
use crate::{
    Store,
    accounts::{Result, crypto, dto::Object},
};
use sqlx::SqliteConnection;
use std::collections::HashMap;

#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) enum Key {
    Member(String, String),
    User(String),
    Account(String),
    Email(String),
    Access(String),
}

fn field<'a>(fields: &'a Object, key: &str) -> &'a str {
    fields
        .get(key)
        .and_then(|v| v.as_str().or_else(|| Some(v.as_number()?.as_str())))
        .unwrap_or("")
        .trim()
}
#[derive(Clone, Default)]
pub(super) struct Identity {
    pub user: String,
    pub keys: Vec<Key>,
}
impl Identity {
    pub fn stored(fields: &Object) -> Self {
        let account = field(fields, "chatgpt_account_id");
        let user = field(fields, "chatgpt_user_id");
        let email = field(fields, "email");
        let access = field(fields, "access_token");
        let mut keys = Vec::new();
        if !user.is_empty() {
            keys.push(if account.is_empty() {
                Key::User(user.into())
            } else {
                Key::Member(account.into(), user.into())
            });
        } else if account.is_empty() && !email.is_empty() {
            keys.push(Key::Email(email.to_lowercase()));
        }
        if !access.is_empty() {
            keys.push(Key::Access(fingerprint(access)));
        }
        if !account.is_empty() {
            keys.push(Key::Account(account.into()));
        }
        Self {
            user: user.into(),
            keys,
        }
    }
    pub fn incoming(item: &Item) -> Self {
        let mut value = Self::stored(&item.credentials);
        if item.agent {
            value.keys.retain(|k| matches!(k, Key::Account(_)));
        } else if !item.credentials.contains_key("refresh_token") {
            value.keys.retain(|k| matches!(k, Key::Access(_)));
        }
        value
    }
    fn compatible(&self, key: &Key, other: &str) -> bool {
        !matches!(key, Key::Account(_))
            || self.user.is_empty()
            || other.is_empty()
            || self.user == other
    }
    pub fn seen(&self, seen: &mut HashMap<Key, (usize, String)>, index: usize) -> Option<usize> {
        for k in &self.keys {
            if let Some((prev, user)) = seen.get(k)
                && self.compatible(k, user)
            {
                return Some(*prev);
            }
        }
        for k in &self.keys {
            seen.insert(k.clone(), (index, self.user.clone()));
        }
        None
    }
}
#[derive(Default)]
pub(super) struct Index {
    by_key: HashMap<Key, Vec<String>>,
    by_id: HashMap<String, Identity>,
}
impl Index {
    pub async fn load(store: &Store, db: &mut SqliteConnection) -> Result<Self> {
        use futures_util::TryStreamExt;
        let mut stream=sqlx::query_as::<_,(String,Vec<u8>)>("SELECT a.id,d.envelope FROM upstream_accounts a JOIN upstream_account_data d ON d.account_id=a.id WHERE a.platform='openai' AND a.account_type='oauth' AND a.deleted_at IS NULL AND a.parent_account_id IS NULL ORDER BY d.created_at DESC,a.id DESC").fetch(db);
        let mut index = Self::default();
        while let Some((id, sealed)) = stream.try_next().await? {
            let fields = crypto::open(&store.1, &id, &sealed)?;
            index.add(id, Identity::stored(&fields.credentials));
        }
        Ok(index)
    }
    pub async fn load_visible(
        store: &Store,
        db: &mut SqliteConnection,
        policy: &crate::settings::ScopedKeyPolicy,
    ) -> Result<Self> {
        use futures_util::TryStreamExt;
        let mut rows=sqlx::query_as::<_,(String,String)>("SELECT a.id,(SELECT json_group_array(g.group_id) FROM upstream_account_groups g WHERE g.account_id=a.id) FROM upstream_accounts a WHERE a.platform='openai' AND a.account_type='oauth' AND a.deleted_at IS NULL AND a.parent_account_id IS NULL").fetch(&mut *db);
        let mut visible = Vec::new();
        while let Some((id, memberships)) = rows.try_next().await? {
            let groups: Vec<String> =
                serde_json::from_str(&memberships).map_err(|_| crate::accounts::Error::Storage)?;
            if policy.allows_account("accounts.credentials", "openai", "oauth", &groups) {
                visible.push(id);
            }
        }
        drop(rows);
        let mut index = Self::default();
        for ids in visible.chunks(512) {
            let mut rows=sqlx::query_as::<_,(String,Vec<u8>)>("SELECT d.account_id,d.envelope FROM json_each(?) j JOIN upstream_account_data d ON d.account_id=j.value").bind(serde_json::json!(ids).to_string()).fetch(&mut *db);
            while let Some((id, sealed)) = rows.try_next().await? {
                let fields = crypto::open(&store.1, &id, &sealed)?;
                index.add(id, Identity::stored(&fields.credentials));
            }
        }
        Ok(index)
    }
    pub fn add(&mut self, id: String, identity: Identity) {
        let previous = self
            .by_id
            .insert(id.clone(), identity.clone())
            .unwrap_or_default();
        for k in previous.keys.iter().filter(|k| !identity.keys.contains(k)) {
            if let Some(candidates) = self.by_key.get_mut(k) {
                candidates.retain(|v| v != &id);
            }
        }
        for k in identity
            .keys
            .into_iter()
            .filter(|k| !previous.keys.contains(k))
        {
            self.by_key.entry(k).or_default().push(id.clone());
        }
    }
    pub fn find(&self, item: &Identity, newest_id: bool) -> Option<(&str, bool)> {
        for key in &item.keys {
            let mut matching = self
                .by_key
                .get(key)
                .into_iter()
                .flatten()
                .filter(|id| item.compatible(key, &self.by_id[*id].user));
            let selected = if newest_id {
                matching.max()
            } else {
                matching.next()
            };
            if let Some(id) = selected {
                let backfill = matches!(key, Key::Account(_))
                    && !item.user.is_empty()
                    && self.by_id[id].user.is_empty();
                return Some((id, backfill));
            }
        }
        None
    }
}
