mod connections;
pub(super) use connections::{Continuation, Slot};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use super::OpenAiWsConfig;

#[derive(Default)]
struct Counts {
    keys: HashMap<String, usize>,
}

#[derive(Clone)]
pub(crate) struct Pool {
    pub(in crate::personal_keys::gateway) config: Arc<OpenAiWsConfig>,
    state: Arc<Mutex<Counts>>,
    pub(super) capacity: usize,
    pub(super) connections: connections::Connections,
    pub(super) turn_states: Arc<super::turn_state::Cache>,
    pub(super) messages_sessions: Arc<super::http::messages_session::Cache>,
    pub(super) history: Arc<super::http::encrypted::History>,
    pub(in crate::personal_keys::gateway) transient:
        Arc<crate::accounts::openai_health::transient::Transient>,
}

pub(super) struct Ingress {
    pool: Pool,
    pub user: String,
    pub key: String,
    pub group: Option<String>,
    pub codex_client: bool,
    pub(super) turn_headers: super::turn_state::Handshake,
}
impl Pool {
    pub(crate) fn new(config: OpenAiWsConfig, deployment_capacity: usize) -> Self {
        Self {
            capacity: config.max.unwrap_or(deployment_capacity),
            config: Arc::new(config),
            state: Default::default(),
            connections: Default::default(),
            messages_sessions: Default::default(),
            turn_states: Default::default(),
            history: Default::default(),
            transient: Default::default(),
        }
    }
    pub(super) fn metrics(&self) -> (usize, usize) {
        (self.connections.open(), self.capacity)
    }
    pub(super) fn admit(
        &self,
        user: String,
        key: String,
        group: Option<String>,
        key_limit: usize,
        codex_client: bool,
        turn_headers: super::turn_state::Handshake,
    ) -> Option<Ingress> {
        let mut c = self.state.lock().unwrap();
        if key_limit > 0 && c.keys.get(&key).copied().unwrap_or(0) >= key_limit {
            return None;
        }
        *c.keys.entry(key.clone()).or_default() += 1;
        Some(Ingress {
            pool: self.clone(),
            user,
            key,
            group,
            codex_client,
            turn_headers,
        })
    }
}
fn release(map: &mut HashMap<String, usize>, id: &str) {
    let n = map.get_mut(id).expect("live lease");
    *n -= 1;
    if *n == 0 {
        map.remove(id);
    }
}
impl Drop for Ingress {
    fn drop(&mut self) {
        let mut c = self.pool.state.lock().unwrap();
        release(&mut c.keys, &self.key);
    }
}
