use crate::Store;
use hmac::{Hmac, Mac};
use sha2::Sha256;
impl Store {
    pub(in crate::auth) fn wechat_lookup_tag(&self, kind: &[u8], parts: &[&str]) -> Vec<u8> {
        let mut mac = Hmac::<Sha256>::new_from_slice(&self.1.wechat_index).expect("fixed size key");
        mac.update(kind);
        for part in parts {
            mac.update(&(part.len() as u64).to_be_bytes());
            mac.update(part.as_bytes());
        }
        mac.finalize().into_bytes().to_vec()
    }
}
