// Adapted from Codex Proxy RS 63955e6d (Apache-2.0), modified for EasyApi.
//! Chat 解析与直接转换的安全错误事实

/// 协议层错误不持有请求内容或上游凭据
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChatError {
    MissingField {
        field: String,
    },
    InvalidType {
        field: String,
        expected: &'static str,
    },
    EmptyField {
        field: String,
    },
    InvalidValue {
        field: String,
    },
    UnsupportedField {
        field: String,
    },
    UnsupportedCombination {
        field: &'static str,
        other: &'static str,
    },
    InvalidResponse,
    IncompleteStream,
}

impl ChatError {
    /// Provider 保留静态分类提示，字段路径通过独立合同交付，不展开内部错误来源
    pub const fn safe_message(&self) -> &'static str {
        match self {
            Self::MissingField { .. } => "A required parameter is missing.",
            Self::InvalidType { .. } => "The parameter has an invalid type.",
            Self::EmptyField { .. } => "The parameter must not be empty.",
            Self::InvalidValue { .. } => "The parameter has an invalid value.",
            Self::UnsupportedField { .. } => "The parameter is not supported by this upstream.",
            Self::UnsupportedCombination { .. } => {
                "The requested parameter combination is not supported."
            }
            Self::InvalidResponse => {
                "The upstream response cannot be represented as a Chat completion."
            }
            Self::IncompleteStream => "The upstream stream ended before its terminal event.",
        }
    }
}

pub(super) fn invalid(field: &str) -> ChatError {
    ChatError::InvalidValue {
        field: field.to_owned(),
    }
}

pub(super) fn unsupported(field: &str) -> ChatError {
    ChatError::UnsupportedField {
        field: field.to_owned(),
    }
}
