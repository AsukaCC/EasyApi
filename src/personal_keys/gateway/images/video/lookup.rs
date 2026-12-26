use super::*;

pub(super) fn missing() -> Error {
    Error::new(404, "not_found_error", "Video request not found")
}
