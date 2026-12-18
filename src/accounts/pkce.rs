use super::{Error, Result};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use sha2::{Digest, Sha256};

pub(super) struct Pkce {
    pub session_id: String,
    pub state: String,
    pub verifier: String,
    pub challenge: String,
}

fn random<const N: usize>() -> Result<[u8; N]> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|_| Error::Storage)?;
    Ok(bytes)
}
impl Pkce {
    pub(super) fn generate() -> Result<Self> {
        Self::with_values(
            URL_SAFE_NO_PAD.encode(random::<32>()?),
            URL_SAFE_NO_PAD.encode(random::<32>()?),
        )
    }

    pub(super) fn grok() -> Result<(Self, String)> {
        let pkce = Self::with_values(
            hex::encode(random::<32>()?),
            URL_SAFE_NO_PAD.encode(random::<32>()?),
        )?;
        Ok((pkce, hex::encode(random::<16>()?)))
    }

    pub(super) fn openai() -> Result<Self> {
        Self::with_values(hex::encode(random::<32>()?), hex::encode(random::<64>()?))
    }

    fn with_values(state: String, verifier: String) -> Result<Self> {
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        Ok(Self {
            session_id: hex::encode(random::<16>()?),
            state,
            verifier,
            challenge,
        })
    }
}
