pub(super) mod callback;
pub(in crate::auth) mod ownership;
pub(in crate::auth) mod provider;
mod token;

pub(super) const PATH: &str = "/api/v1/auth/oauth/oidc";
