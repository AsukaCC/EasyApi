//! The admin key test and gateway use the same provider response and scoring contracts.
use super::{
    Fault, authorize_write, invalid,
    profile::{CATEGORIES, Profile, Thresholds, specified_proxy},
    repo,
};
use crate::{Store, auth::scoped::AdminCredential, proxies};
use axum::{
    body::Bytes,
    extract::{State, rejection::BytesRejection},
    response::Response,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    sync::LazyLock,
    time::{Duration, Instant},
};

static RULES: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("typesafe-rules.json"))
        .expect("built-in System One questions")
});

#[derive(Default, Deserialize)]
struct Test {
    engine: Option<String>,
    thresholds: Option<Thresholds>,
    api_keys: Option<Vec<String>>,
    base_url: Option<String>,
    model: Option<String>,
    timeout_ms: Option<i64>,
    #[serde(default, deserialize_with = "specified_proxy")]
    proxy_id: Option<Option<String>>,
    prompt: Option<String>,
    images: Option<Vec<String>>,
}

pub(super) struct Input<'a> {
    pub text: &'a str,
    pub image: Option<&'a str>,
}
fn test_image(images: &[String]) -> Result<Option<&str>, Fault> {
    let mut valid = None;
    for image in images.iter().map(|s| s.trim()).filter(|s| !s.is_empty()) {
        if valid.is_some() {
            return Err(invalid(
                "TOO_MANY_MODERATION_TEST_IMAGES",
                "最多上传 1 张测试图片",
            ));
        }
        let large = || invalid("MODERATION_TEST_IMAGE_TOO_LARGE", "测试图片不能超过 8MB");
        if image.len() > 12 << 20 {
            return Err(large());
        }
        if !image.starts_with("data:image/") {
            return Err(invalid(
                "INVALID_MODERATION_TEST_IMAGE",
                "测试图片必须是 data:image/* base64",
            ));
        }
        let (_, data) = image
            .split_once(',')
            .filter(|(head, _)| head.contains(";base64"))
            .ok_or_else(|| {
                invalid(
                    "INVALID_MODERATION_TEST_IMAGE",
                    "测试图片必须是 base64 data URL",
                )
            })?;
        let data: Vec<u8> = data
            .bytes()
            .filter(|b| !matches!(b, b'\r' | b'\n'))
            .collect();
        if STANDARD
            .decode(data)
            .map_err(|_| invalid("INVALID_MODERATION_TEST_IMAGE", "测试图片 base64 无效"))?
            .len()
            > 8 << 20
        {
            return Err(large());
        }
        valid = Some(image);
    }
    Ok(valid)
}
pub(super) async fn test(
    State(store): State<Store>,
    actor: AdminCredential,
    body: Result<Bytes, BytesRejection>,
) -> Result<Response, Fault> {
    let mut tx = store.0.begin().await?;
    if let Err(r) = authorize_write(&mut tx, &actor).await {
        return Ok(r);
    }
    let patch = serde_json::from_slice::<Option<Test>>(&proxies::body_bytes(body)?)
        .map_err(|_| Fault::Bad("Invalid request: invalid moderation test input"))?
        .unwrap_or_default();
    let mut cfg = repo::load(&store, &mut tx).await?;
    tx.commit().await?;
    let engine = patch.engine.filter(|s| !s.is_empty()).unwrap_or(cfg.engine);
    let mut profile = cfg
        .profiles
        .remove(&engine)
        .ok_or_else(|| invalid("INVALID_CONTENT_MODERATION_ENGINE", "内容审计引擎无效"))?;
    if let Some(url) = patch.base_url.filter(|s| !s.trim().is_empty()) {
        profile.base_url = url.trim().trim_end_matches('/').into();
    }
    if let Some(model) = patch.model.filter(|s| !s.trim().is_empty()) {
        profile.model = model.trim().into();
    }
    if let Some(proxy) = patch.proxy_id {
        profile.proxy_id = proxy;
    }
    if let Some(timeout) = patch.timeout_ms.filter(|n| *n > 0) {
        profile.timeout_ms = timeout.min(30000);
    }
    if let Some(values) = patch.thresholds {
        profile.set_thresholds(values);
    }
    let mut seen = HashSet::new();
    let mut keys: Vec<_> = patch
        .api_keys
        .unwrap_or_default()
        .into_iter()
        .map(|v| v.trim().to_owned())
        .filter(|s| !s.is_empty() && seen.insert(s.clone()))
        .collect();
    let configured = keys.is_empty();
    let prompt = super::config::normalized_text(patch.prompt.as_deref().unwrap_or(""));
    let images = patch.images.unwrap_or_default();
    let image = test_image(&images)?;
    let has_input = !prompt.is_empty() || image.is_some();
    if configured {
        if has_input {
            if let Some(i) = store.13.health.next(&engine, &profile.keys) {
                keys.push(profile.keys[i].clone());
            } else {
                let items: Vec<_> = profile
                    .keys
                    .iter()
                    .enumerate()
                    .map(|(i, k)| store.13.health.status(&engine, k, i, true))
                    .collect();
                return Ok(proxies::success(
                    json!({"items":items,"image_count":usize::from(image.is_some())}),
                ));
            }
        } else {
            keys = std::mem::take(&mut profile.keys);
        }
    }
    let input = Input {
        text: if has_input { &prompt } else { "hello" },
        image,
    };
    let mut items = vec![];
    let mut audit = None;
    for (i, key) in keys.iter().enumerate() {
        let start = Instant::now();
        use crate::system_tests::{Outcome, Purpose, Request};
        let mut request = Request::new(Purpose::Moderation);
        request.model = (!keys.iter().any(|k| profile.model.contains(k.as_str())))
            .then_some(profile.model.as_str());
        let ticket = request.start(&store).await?;
        let (http, result) = call(&store, &engine, &profile, key, &input).await;
        ticket
            .finish(&store, Outcome::from_success(result.is_ok()))
            .await?;
        store.13.health.record(
            &engine,
            key,
            http,
            result.as_ref().err().map(String::as_str),
            start.elapsed(),
        );
        if audit.is_none() {
            audit = result.ok();
        }
        items.push(store.13.health.status(&engine, key, i, configured));
    }
    let mut data = json!({"items":items,"image_count":usize::from(image.is_some())});
    if let Some(result) = audit {
        data["audit_result"] = result;
    }
    Ok(proxies::success(data))
}
pub(super) async fn call(
    store: &Store,
    engine: &str,
    profile: &Profile,
    key: &str,
    input: &Input<'_>,
) -> (u16, Result<Value, String>) {
    let typesafe = engine == "typesafe";
    if typesafe && input.text.trim().is_empty() {
        return (
            0,
            Err("typesafe text-only: no text to audit; images were not audited".into()),
        );
    }
    let (path, body) = if typesafe {
        (
            "v1/systemone",
            json!({"model":profile.model,"state":input.text,"questions":*RULES}),
        )
    } else {
        let data = if let Some(url) = input.image {
            let mut parts = vec![];
            if !input.text.is_empty() {
                parts.push(json!({"type":"text","text":input.text}));
            }
            parts.push(json!({"type":"image_url","image_url":{"url":url}}));
            json!(parts)
        } else {
            json!(input.text)
        };
        (
            "v1/moderations",
            json!({"model":profile.model,"input":data}),
        )
    };
    let mut http = 0;
    let result = async {
        let mut url = reqwest::Url::parse(&profile.base_url)
            .map_err(|_| "invalid moderation endpoint".to_owned())?;
        url.path_segments_mut()
            .map_err(|_| "invalid moderation endpoint".to_owned())?
            .pop_if_empty()
            .extend(path.split('/'));
        let client = proxies::account_client(store, profile.proxy_id.as_deref())
            .await
            .ok_or("moderation transport unavailable")?
            .timeout(Duration::from_millis(profile.timeout_ms as u64))
            .build()
            .map_err(|_| "moderation transport unavailable")?;
        let mut response = client
            .post(url)
            .bearer_auth(key)
            .header("content-type", "application/json")
            .body(body.to_string())
            .send()
            .await
            .map_err(|_| "moderation transport unavailable")?;
        http = response.status().as_u16();
        if !response.status().is_success() {
            return Err(format!("{engine} moderation API status {http}"));
        }
        let limit = if typesafe { 1 << 20 } else { 4 << 20 };
        let mut raw = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| "moderation response unavailable")?
        {
            if raw.len() + chunk.len() > limit {
                return Err("moderation response exceeds size limit".into());
            }
            raw.extend_from_slice(&chunk);
        }
        let doc: Value = serde_json::from_slice(&raw).map_err(|_| "invalid moderation response")?;
        evaluate(engine, &doc, &profile.thresholds, input.image.is_some()).map_err(str::to_owned)
    }
    .await;
    (http, result)
}
fn evaluate(
    engine: &str,
    doc: &Value,
    thresholds: &Thresholds,
    image: bool,
) -> Result<Value, &'static str> {
    let model = doc["model"].as_str().unwrap_or("");
    let (scores, version, skipped) = if engine == "typesafe" {
        if model.trim().is_empty() {
            return Err("typesafe invalid response");
        }
        let mut scores = Thresholds::new();
        for (name, _) in CATEGORIES {
            let answer = &doc["answers"][name];
            if answer["type"] != "noul" {
                return Err("typesafe invalid answer");
            }
            let score = answer["noul"]
                .as_f64()
                .filter(|v| (0.0..=1.0).contains(v))
                .ok_or("typesafe invalid answer")?;
            scores.insert(name.into(), score);
        }
        (scores, "content-audit-13-zh-v1", usize::from(image))
    } else {
        let result = doc["results"]
            .as_array()
            .and_then(|r| r.first())
            .ok_or("moderation api returned empty results")?;
        let scores =
            serde_json::from_value::<Option<Thresholds>>(result["category_scores"].clone())
                .map_err(|_| "invalid moderation scores")?
                .unwrap_or_default();
        (scores, "", 0)
    };
    let mut flagged = false;
    let mut highest = "";
    let mut score = 0.0;
    for (category, _) in CATEGORIES {
        let value = scores.get(category).copied().unwrap_or(0.0);
        if highest.is_empty() || value > score {
            highest = category;
            score = value;
        }
        flagged |= value >= thresholds[category];
    }
    for (k, &v) in &scores {
        if v > score {
            highest = k;
            score = v;
        }
    }
    Ok(
        json!({"engine_meta":{"engine":engine,"model":model,"rules_version":version,"skipped_images":skipped},
        "flagged":flagged,"highest_category":highest,"highest_score":score,"composite_score":score,"category_scores":scores,"thresholds":thresholds}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn system_one_requires_thirteen_probabilities_and_handles_ties() {
        let profile = Profile::new("typesafe");
        let mut answers: serde_json::Map<String, Value> = CATEGORIES
            .into_iter()
            .map(|(k, _)| (k.into(), json!({"type":"noul","noul":0.0})))
            .collect();
        answers.insert("hate".into(), json!({"type":"noul","noul":0.65}));
        answers.insert(
            "hate/threatening".into(),
            json!({"type":"noul","noul":0.65}),
        );
        let mut doc = json!({"model":"artificial","answers":answers});
        let result = evaluate("typesafe", &doc, &profile.thresholds, true).unwrap();
        assert_eq!(result["flagged"], true);
        assert_eq!(result["highest_category"], "hate");
        assert_eq!(result["engine_meta"]["skipped_images"], 1);
        doc["answers"]["violence"]["noul"] = json!(1.1);
        assert!(evaluate("typesafe", &doc, &profile.thresholds, true).is_err());
    }
}
