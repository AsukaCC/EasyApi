use super::*;

pub(super) fn payload(model: &str, prompt: &str) -> Value {
    let prompt = match prompt.trim() {
        "" => "A red ball bouncing once on a white floor, short simple motion.",
        s => s,
    };
    json!({"model":model,"prompt":prompt,"duration":6,"aspect_ratio":"16:9","resolution":"480p"})
}
