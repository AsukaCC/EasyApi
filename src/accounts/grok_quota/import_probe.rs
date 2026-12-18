//! Best-effort quota observation after committing new admin-created accounts.
use crate::{Store, auth::scoped::AdminCredential};
use futures_util::FutureExt;
use std::{
    collections::{HashSet, VecDeque},
    panic::AssertUnwindSafe,
    sync::Mutex,
    time::Duration,
};

#[derive(Default)]
pub(crate) struct Queue(Mutex<State>);

#[derive(Default)]
struct State {
    waiting: VecDeque<(String, AdminCredential)>,
    outstanding: HashSet<String>,
    workers: usize,
}

pub(in crate::accounts) fn schedule(store: &Store, actor: &AdminCredential, id: &str) {
    let mut state = store.15.0.lock().expect("Grok probe queue poisoned");
    if state.waiting.len() >= 64 {
        eprintln!("Grok quota observation queue full for account {id}");
        return;
    }
    if !state.outstanding.insert(id.to_owned()) {
        return;
    }
    state.waiting.push_back((id.to_owned(), actor.clone()));
    if state.workers < 3 {
        state.workers += 1;
        tokio::spawn(worker(store.clone()));
    }
}

async fn worker(store: Store) {
    loop {
        let (id, actor) = {
            let mut state = store.15.0.lock().expect("Grok probe queue poisoned");
            match state.waiting.pop_front() {
                Some(task) => task,
                None => {
                    state.workers -= 1;
                    return;
                }
            }
        };
        let probe = super::billing::manual(&store, &actor, &id);
        let outcome = tokio::time::timeout(
            Duration::from_secs(25),
            AssertUnwindSafe(probe).catch_unwind(),
        )
        .await;
        match outcome {
            Ok(Ok(Ok(_))) => {}
            Ok(Ok(Err(_))) => eprintln!("Grok quota observation failed for account {id}"),
            Ok(Err(_)) => eprintln!("Grok quota worker panicked for account {id}"),
            Err(_) => eprintln!("Grok quota observation timed out for account {id}"),
        }
        store
            .15
            .0
            .lock()
            .expect("Grok probe queue poisoned")
            .outstanding
            .remove(&id);
    }
}
