use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use zeroize::Zeroizing;

pub(crate) struct Keys(Vec<Zeroizing<Vec<u8>>>);

#[derive(Serialize, Deserialize, Default, Debug)]
#[serde(default)]
pub(crate) struct Claims {
    pub oid: String,
    pub uid: String,
    pub pi: String,
    pub pk: String,
    pub pt: String,
    pub ru: String,
    pub iat: i64,
    pub exp: i64,
}

impl Keys {
    pub(crate) fn configured() -> anyhow::Result<Self> {
        let key = Zeroizing::new(std::env::var("PAYMENT_RESUME_SIGNING_KEY").unwrap_or_default());
        let previous = Zeroizing::new(std::env::var("TOTP_ENCRYPTION_KEY").unwrap_or_default());
        Self::new(&key, &previous)
    }
    fn new(key: &str, previous: &str) -> anyhow::Result<Self> {
        let key = key.trim();
        let previous = previous.trim();
        let mut keys = Vec::new();
        if !key.is_empty() {
            let bytes = if key.len() >= 64 {
                hex::decode(key).unwrap_or_else(|_| key.as_bytes().to_vec())
            } else {
                key.as_bytes().to_vec()
            };
            keys.push(Zeroizing::new(bytes));
        }
        if !previous.is_empty() {
            let bytes = hex::decode(previous)
                .ok()
                .filter(|b| b.len() == 32)
                .ok_or_else(|| anyhow::anyhow!("invalid configured payment fallback key"))?;
            keys.push(Zeroizing::new(bytes));
        }
        Ok(Self(keys))
    }
    pub(crate) fn available(&self) -> bool {
        !self.0.is_empty()
    }
    pub(crate) fn issue(&self, claims: &Claims) -> Option<String> {
        self.sign(claims)
    }
    fn sign(&self, claims: &impl Serialize) -> Option<String> {
        let key = self.0.first()?;
        let payload = URL_SAFE_NO_PAD.encode(serde_json::to_vec(claims).ok()?);
        let mut mac = Hmac::<Sha256>::new_from_slice(key).ok()?;
        mac.update(payload.as_bytes());
        Some(format!(
            "{payload}.{}",
            URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes())
        ))
    }
    pub(crate) fn issue_wechat(&self, mut claims: WechatClaims, now: i64) -> Option<String> {
        if claims.openid.trim().is_empty() {
            return None;
        }
        claims.tk = "wechat_payment_resume".into();
        claims.iat = now;
        claims.exp = now.checked_add(900)?;
        claims.pt = "wxpay".into();
        if claims.ot.is_empty() {
            claims.ot = "balance".into()
        }
        self.sign(&claims)
    }
    pub(crate) fn verify(&self, token: &str, now: i64) -> Result<Claims, &'static str> {
        let claims: Claims = self
            .decode(token)
            .ok_or("resume token payload is invalid")?;
        if claims.oid.is_empty() {
            return Err("resume token missing order id");
        }
        if claims.exp > 0 && now > claims.exp {
            return Err("resume token has expired");
        }
        Ok(claims)
    }

    pub(crate) fn verify_wechat(
        &self,
        token: &str,
        now: i64,
    ) -> Result<WechatClaims, &'static str> {
        let mut claims: WechatClaims = self
            .decode(token)
            .ok_or("wechat payment resume token payload is invalid")?;
        if claims.tk != "wechat_payment_resume" {
            return Err("wechat payment resume token type mismatch");
        }
        claims.openid = claims.openid.trim().to_owned();
        if claims.openid.is_empty() {
            return Err("wechat payment resume token missing openid");
        }
        if claims.exp > 0 && now > claims.exp {
            return Err("wechat payment resume token has expired");
        }
        claims.pt = crate::payment_config::base_method(&claims.pt).to_owned();
        if claims.pt.is_empty() {
            claims.pt = "wxpay".into()
        }
        if claims.ot.is_empty() {
            claims.ot = "balance".into()
        }
        Ok(claims)
    }

    fn decode<T: serde::de::DeserializeOwned>(&self, token: &str) -> Option<T> {
        let (payload, sig) = token.trim().split_once('.')?;
        let sig = URL_SAFE_NO_PAD.decode(sig).ok()?;
        let valid = self.0.iter().any(|k| {
            let mut mac = Hmac::<Sha256>::new_from_slice(k).expect("HMAC accepts any key length");
            mac.update(payload.as_bytes());
            mac.verify_slice(&sig).is_ok()
        });
        if !valid {
            return None;
        }
        let bytes = Zeroizing::new(URL_SAFE_NO_PAD.decode(payload).ok()?);
        serde_json::from_slice(&bytes).ok()
    }
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct WechatClaims {
    pub(crate) tk: String,
    pub(crate) exp: i64,
    pub(crate) iat: i64,
    pub(crate) rd: String,
    pub(crate) scp: String,
    pub openid: String,
    pub pt: String,
    pub amt: String,
    pub ot: String,
    pub pid: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wechat_resume_accepts_rotated_keys_and_checks_type_and_expiry() {
        let old = Keys::new("", &"ab".repeat(32)).unwrap();
        let rotated = Keys::new("test-rotation", &"ab".repeat(32)).unwrap();
        let signed = |fields: serde_json::Value| old.sign(&fields).unwrap();
        let token = signed(
            serde_json::json!({"tk":"wechat_payment_resume","openid":" open ","pt":"wxpay_direct","amt":"12.50","iat":100,"exp":200}),
        );
        let claims = rotated.verify_wechat(&token, 200).ok().unwrap();
        assert_eq!(
            (&*claims.openid, &*claims.pt, &*claims.ot, &*claims.amt),
            ("open", "wxpay", "balance", "12.50")
        );
        assert!(rotated.verify(&token, 200).is_err());
        assert!(rotated.verify_wechat(&token, 201).is_err());
        for fields in [
            serde_json::json!({"oid":"site","openid":"open"}),
            serde_json::json!({"tk":"wechat_payment_resume","openid":" "}),
        ] {
            assert!(rotated.verify_wechat(&signed(fields), 100).is_err());
        }
    }

    #[test]
    fn rotation_verifies_an_existing_token_until_expiry() {
        let old = Keys::new("", &"ab".repeat(32)).unwrap();
        let rotated = Keys::new("test-rotation", &"ab".repeat(32)).unwrap();
        let claims = Claims {
            oid: "order".into(),
            exp: 200,
            iat: 100,
            ..Default::default()
        };
        let token = old.issue(&claims).unwrap();
        assert_eq!(rotated.verify(&token, 200).unwrap().oid, "order");
        assert_eq!(
            rotated.verify(&token, 201).unwrap_err(),
            "resume token has expired"
        );
        assert!(old.verify(&rotated.issue(&claims).unwrap(), 100).is_err());
        assert!(Keys::new("", "").unwrap().issue(&claims).is_none());
    }
}
