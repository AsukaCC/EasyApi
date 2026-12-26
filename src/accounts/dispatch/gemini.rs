//! Model family lookup retained for historical availability records.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action {
    Generate,
    Stream,
    Count,
}
impl std::str::FromStr for Action {
    type Err = &'static str;
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim() {
            "generateContent" => Ok(Self::Generate),
            "streamGenerateContent" => Ok(Self::Stream),
            "countTokens" => Ok(Self::Count),
            _ => Err("Unsupported Gemini action"),
        }
    }
}
impl Action {
    pub fn method(self) -> &'static str {
        match self {
            Self::Generate => "generateContent",
            Self::Stream => "streamGenerateContent",
            Self::Count => "countTokens",
        }
    }

    pub fn query(self) -> Option<&'static str> {
        (self == Self::Stream).then_some("alt=sse")
    }
}

const GEMINI: &str = "antigravity:gemini";

fn normalized(raw: &str) -> String {
    let name = raw.trim().to_ascii_lowercase();
    name.rsplit_once("/models/")
        .map(|(_, model)| model)
        .unwrap_or_else(|| name.strip_prefix("models/").unwrap_or(&name))
        .to_owned()
}

pub(in crate::accounts) fn shared_limit(model: &str) -> Option<&'static str> {
    normalized(model).starts_with("gemini-").then_some(GEMINI)
}
