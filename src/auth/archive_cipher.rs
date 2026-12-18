use crate::{Store, auth::Error};
use chacha20poly1305::{
    XNonce,
    aead::{Aead, Payload},
};
use zeroize::Zeroizing;
impl Store {
    pub(crate) fn archive_seal(&self, aad: &str, data: &[u8]) -> Result<Vec<u8>, Error> {
        let mut nonce = [0; 24];
        getrandom::fill(&mut nonce).map_err(|_| Error::Unavailable)?;
        let mut envelope = nonce.to_vec();
        envelope.extend(
            self.1
                .legacy_archive
                .encrypt(
                    XNonce::from_slice(&nonce),
                    Payload {
                        aad: aad.as_bytes(),
                        msg: data,
                    },
                )
                .map_err(|_| Error::Unavailable)?,
        );
        Ok(envelope)
    }

    pub(crate) fn archive_open(&self, aad: &str, data: &[u8]) -> Result<Zeroizing<Vec<u8>>, Error> {
        let (nonce, msg) = data.split_at_checked(24).ok_or(Error::Unavailable)?;
        Ok(Zeroizing::new(
            self.1
                .legacy_archive
                .decrypt(
                    XNonce::from_slice(nonce),
                    Payload {
                        aad: aad.as_bytes(),
                        msg,
                    },
                )
                .map_err(|_| Error::Unavailable)?,
        ))
    }
}
