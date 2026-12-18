//! Prefixes are hashed before taking the shared index lock. No message bodies are cached.
use super::*;
use serde::Deserialize;
use serde_json::value::RawValue;
use std::borrow::Cow;
use xxhash_rust::xxh64::xxh64;

type Hash = [u8; 32];

#[derive(Deserialize)]
struct Message<'a> {
    #[serde(default, borrow)]
    role: Cow<'a, str>,
    #[serde(borrow)]
    content: Option<&'a RawValue>,
}
#[derive(Deserialize)]
struct Request<'a> {
    #[serde(borrow)]
    system: Option<&'a RawValue>,
    #[serde(borrow)]
    messages: Vec<Message<'a>>,
}

pub(in crate::personal_keys::gateway) struct Chain(Vec<Hash>);
impl Chain {
    pub(in crate::personal_keys::gateway) fn parse(raw: &[u8]) -> Option<Self> {
        let req: Request<'_> = serde_json::from_slice(raw).ok()?;
        let mut chain = Sha256::new();
        let mut prefixes = Vec::new();
        let mut append = |tag: u8, content: &RawValue| {
            let mut n = xxh64(content.get().as_bytes(), 0);
            // A u64 takes at most 13 base-36 digits.
            let mut digits = [0u8; 13];
            let mut i = digits.len();
            loop {
                i -= 1;
                digits[i] = b"0123456789abcdefghijklmnopqrstuvwxyz"[(n % 36) as usize];
                n /= 36;
                if n == 0 {
                    break;
                }
            }
            if !prefixes.is_empty() {
                chain.update(b"-");
            }
            chain.update([tag, b':']);
            chain.update(&digits[i..]);
            prefixes.push(chain.clone().finalize().into());
        };
        if let Some(system) = req.system {
            append(b's', system);
        }
        for m in req.messages {
            if let Some(content) = m.content {
                append(
                    if m.role.trim() == "assistant" {
                        b'a'
                    } else {
                        b'u'
                    },
                    content,
                );
            }
        }
        (!prefixes.is_empty()).then_some(Self(prefixes))
    }
}

#[derive(Clone, Copy, Hash, Eq, PartialEq)]
struct Key {
    namespace: Hash,
    prefix: Hash,
}
struct Entry {
    seed: String,
    updated: Instant,
}
pub(super) struct Index(Mutex<LruCache<Key, Entry>>);
impl Default for Index {
    fn default() -> Self {
        Self(Mutex::new(LruCache::new(MAX_SESSIONS)))
    }
}
pub(super) struct Match {
    index: Arc<Index>,
    key: Key,
    matched: Option<(Key, Instant)>,
    pub(super) seed: String,
}
impl Index {
    pub(super) fn resolve(
        self: &Arc<Self>,
        account: &str,
        caller: &str,
        chain: &Chain,
        ttl: Duration,
    ) -> Match {
        let mut namespace = Sha256::new();
        for id in [account, caller] {
            namespace.update((id.len() as u64).to_be_bytes());
            namespace.update(id);
        }
        let namespace = namespace.finalize().into();
        let key = Key {
            namespace,
            prefix: *chain.0.last().expect("nonempty digest chain"),
        };
        let mut entries = self.0.lock().unwrap();
        let found = (!entries.is_empty())
            .then(|| {
                chain.0.iter().rev().find_map(|prefix| {
                    let candidate = Key {
                        namespace,
                        prefix: *prefix,
                    };
                    let entry = entries.get(&candidate)?;
                    if entry.updated.elapsed() >= ttl {
                        entries.remove(&candidate);
                        return None;
                    }
                    Some((candidate, entry.updated, entry.seed.clone()))
                })
            })
            .flatten();
        let (matched, seed) = match found {
            Some((matched, at, seed)) => (Some((matched, at)), seed),
            None => (
                None,
                format!("anthropic-digest-{}", hex::encode(&key.prefix[..8])),
            ),
        };
        Match {
            index: Arc::clone(self),
            key,
            matched,
            seed,
        }
    }
}
impl Match {
    pub(super) fn commit(&self) {
        let mut entries = self.index.0.lock().unwrap();
        if let Some((old, at)) = self.matched
            && old != self.key
            && entries.get(&old).is_some_and(|e| e.updated == at)
        {
            entries.remove(&old);
        }
        entries.insert(
            self.key,
            Entry {
                seed: self.seed.clone(),
                updated: Instant::now(),
            },
        );
    }
}
