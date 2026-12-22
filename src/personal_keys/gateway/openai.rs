//! The single provider registered at startup. HTTP, WS, Live and the
//! model catalogue share the same instance for all API aliases.
use super::{OpenAiWsConfig, Store, count, live, model_list, responses_ws};

pub(super) const NAME: &str = "openai";

pub(super) struct Provider {
    pub(super) live_origins: live::Origins,
    pub(super) manifests: model_list::ManifestCache,
    pub(super) dispatch: count::Dispatch,
    pub(super) ws: responses_ws::Pool,
}

impl Provider {
    pub(super) fn new(
        store: &Store,
        origin: Option<&str>,
        reserve: &str,
        config: OpenAiWsConfig,
    ) -> anyhow::Result<Self> {
        Ok(Self {
            live_origins: live::Origins::new(&store.8.mcp_origins),
            manifests: Default::default(),
            dispatch: count::Dispatch::new(origin, reserve)?,
            ws: responses_ws::Pool::new(config),
        })
    }
}
