//! ModelTrace v6, MIT. Only the pinned program runs in the embedded runtime.
use super::{DIMENSION, Fingerprint, QUERY_COUNT, REVISION};
use base64::{Engine, engine::general_purpose::STANDARD};
use rquickjs::{Context, Function, Runtime};
use std::time::{Duration, Instant};

// Inputs and the portable bank are data, never JavaScript source. No filesystem,
// network, module loader or process bindings are installed.
const DRIVER: &str = r#"
const Buffer = {from: (value) => Uint8Array.from(decodeTensor(value))};
const bank = JSON.parse(bankText);
const score = function(samples) {
    const outputs = JSON.parse(samples).map(numbers => ({text:numbers.join(',')}));
    const result = analyzeGlobalOutputs(outputs, bank);
    if (result.used_outputs !== outputs.length) throw Error('incomplete');
    return JSON.stringify({models:result.results, families:result.family_probabilities,
        unknown_probability:result.unknown_probability, decision:result.decision,
        accepted_model:result.accepted_model || null, reject_reason:result.reject_reason || null});
};
score
"#;

fn run(samples: &[Vec<u16>], deadline: Instant) -> rquickjs::Result<String> {
    let runtime = Runtime::new()?;
    runtime.set_memory_limit(128 << 20);
    runtime.set_max_stack_size(512 << 10);
    runtime.set_interrupt_handler(Some(Box::new(move || Instant::now() >= deadline)));
    let context = Context::full(&runtime)?;
    context.with(|ctx| {
        let decoder = Function::new(ctx.clone(), |text: String| {
            STANDARD
                .decode(text)
                .map_err(|_| rquickjs::Error::new_from_js("base64", "bytes"))
        })?;
        ctx.globals().set("decodeTensor", decoder)?;
        ctx.globals()
            .set("bankText", include_str!("unified_bank.json"))?;
        ctx.eval::<(), _>(include_str!("fingerprint-core.js"))?;
        let score: Function = ctx.eval(DRIVER)?;
        score.call((serde_json::to_string(samples).expect("integer samples"),))
    })
}

pub fn analyze(samples: &[Vec<u16>]) -> Result<Fingerprint, &'static str> {
    if samples.len() != QUERY_COUNT {
        return Err("three valid outputs required");
    }
    for sample in samples {
        if sample.len() < 80 {
            return Err("insufficient numbers");
        }
        if sample.iter().any(|n| !(1..=DIMENSION as u16).contains(n)) {
            return Err("number out of range");
        }
    }
    let deadline = Instant::now() + Duration::from_secs(30);
    let raw = run(samples, deadline).map_err(|_| {
        if Instant::now() >= deadline {
            "analysis_timeout"
        } else {
            "scoring failed"
        }
    })?;
    let mut result: Fingerprint = serde_json::from_str(&raw).map_err(|_| "invalid result")?;
    if result.models.as_ref().is_none_or(Vec::is_empty)
        || result.unknown_probability.is_none()
        || !matches!(result.decision.as_deref(), Some("accept" | "reject"))
    {
        return Err("incomplete result");
    }
    result.revision = REVISION.into();
    Ok(result)
}
