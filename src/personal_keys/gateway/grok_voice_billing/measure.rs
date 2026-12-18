use super::*;
use serde_json::{Value, value::RawValue};
use std::{collections::BTreeMap, time::Duration};

pub(in crate::personal_keys::gateway) struct Input {
    pub mode: Mode,
    pub audit: Option<Value>,
    pub(super) model: Option<String>,
    estimated: BigDecimal,
    chars: usize,
    client_seconds: Option<BigDecimal>,
}

impl Input {
    pub(in crate::personal_keys::gateway) fn read(mode: Mode, body: &[u8]) -> Result<Self> {
        let mut chars = 0;
        let mut audit = None;
        let mut client_seconds = None;
        let estimated = match mode {
            Mode::Realtime => BigDecimal::from(60),
            Mode::Tts => {
                let doc: BTreeMap<&str, &RawValue> =
                    serde_json::from_slice(body).unwrap_or_default();
                let mut spoken = None;
                for key in ["input", "text", "prompt"] {
                    let Some(raw) = doc.get(key) else { continue };
                    let text = match serde_json::from_str::<String>(raw.get()) {
                        Ok(s) => {
                            if spoken.is_none() {
                                spoken = Some(s.trim().to_owned());
                            }
                            s
                        }
                        Err(_) if raw.get() == "null" => continue,
                        Err(_) => raw.get().to_owned(),
                    };
                    if chars == 0 {
                        chars = text.trim().chars().count();
                    }
                }
                if chars == 0 {
                    chars = body.len();
                }
                let input = spoken.unwrap_or_default();
                let estimate = BigDecimal::from(input.chars().count() as u64);
                audit = Some(if input.is_empty() {
                    serde_json::from_slice(body).unwrap_or_else(|_| serde_json::json!({}))
                } else {
                    serde_json::json!({"messages":[{"role":"user","content":input}]})
                });
                estimate
            }
            Mode::Stt => {
                if let Ok(doc) = serde_json::from_slice::<Value>(body) {
                    client_seconds = seconds(&doc["duration_seconds"])?;
                }
                BigDecimal::from(body.len() as u64) / 16000
            }
        };
        Ok(Self {
            mode,
            model: None,
            audit,
            estimated,
            chars,
            client_seconds,
        })
    }
    pub(in crate::personal_keys::gateway) fn realtime(model: String) -> Self {
        Self {
            mode: Mode::Realtime,
            model: Some(model),
            audit: None,
            estimated: BigDecimal::from(60),
            chars: 0,
            client_seconds: None,
        }
    }
    pub(super) fn estimate(&self) -> &BigDecimal {
        &self.estimated
    }

    pub(super) fn measured(&self, bytes: &[u8], elapsed: Duration) -> Result<BigDecimal> {
        if self.mode == Mode::Tts {
            return Ok(BigDecimal::from(self.chars as u64));
        }
        if self.mode == Mode::Realtime {
            return Ok(BigDecimal::new(elapsed.as_nanos().into(), 9));
        }
        let doc: Value = serde_json::from_slice(bytes).unwrap_or_default();
        let mut reported = None;
        for v in [
            &doc["duration"],
            &doc["duration_seconds"],
            &doc["audio_duration"],
            &doc["usage"]["seconds"],
        ] {
            if let Some(n) = seconds(v)? {
                reported = Some(n);
                break;
            }
        }
        let wall = BigDecimal::new(elapsed.as_nanos().into(), 9);
        let mut duration = reported
            .or_else(|| (wall > 0).then(|| wall.clone()))
            .or_else(|| self.client_seconds.clone())
            .unwrap_or_else(|| self.estimated.clone());
        if self.client_seconds.as_ref() == Some(&duration) {
            let floor = wall.max(self.estimated.clone());
            if &duration * 2 < floor {
                duration = floor;
            }
        }
        Ok(duration)
    }
}
fn seconds(value: &Value) -> Result<Option<BigDecimal>> {
    let Some(n) = value.as_number() else {
        return Ok(None);
    };
    let d: BigDecimal = n.as_str().parse().map_err(|_| Error::storage())?;
    if d <= 0 {
        return Ok(None);
    }
    if d.fractional_digit_count().unsigned_abs() > 128 || n.as_str().len() > 256 {
        return Err(Error::storage());
    }
    Ok(Some(d))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tts_separates_admission_text_from_measured_characters() {
        let body = r#"{"input":"  ","text":"你🙂 "}"#.as_bytes();
        let input = Input::read(Mode::Tts, body)
            .ok()
            .expect("valid synthetic audio fixture");
        assert_eq!(input.estimate(), &BigDecimal::from(0));
        assert_eq!(
            input
                .measured(&[], Duration::ZERO)
                .ok()
                .expect("valid synthetic audio fixture"),
            BigDecimal::from(2)
        );
        let fallback = Input::read(Mode::Tts, b"raw")
            .ok()
            .expect("valid synthetic audio fixture");
        assert_eq!(
            fallback
                .measured(&[], Duration::ZERO)
                .ok()
                .expect("valid synthetic audio fixture"),
            BigDecimal::from(3)
        );
    }

    #[test]
    fn stt_prefers_reported_duration_and_checks_echoed_client_seconds() {
        let input = Input::read(Mode::Stt, br#"{"duration_seconds":1}"#)
            .ok()
            .expect("valid synthetic audio fixture");
        let elapsed = Duration::from_secs(10);
        for (response, expected) in [
            (br#"{"usage":{"seconds":4}}"#.as_slice(), 4),
            (br#"{"duration":1}"#.as_slice(), 10),
            (b"{}".as_slice(), 10),
        ] {
            assert_eq!(
                input
                    .measured(response, elapsed)
                    .ok()
                    .expect("valid synthetic audio fixture"),
                BigDecimal::from(expected)
            );
        }
        assert_eq!(
            input
                .measured(b"{}", Duration::ZERO)
                .ok()
                .expect("valid synthetic audio fixture"),
            BigDecimal::from(1)
        );
        let media = vec![0; 8000];
        let multipart = Input::read(Mode::Stt, &media)
            .ok()
            .expect("valid synthetic audio fixture");
        assert_eq!(
            multipart
                .measured(b"{}", Duration::ZERO)
                .ok()
                .expect("valid synthetic audio fixture"),
            BigDecimal::new(5.into(), 1)
        );
    }
}
