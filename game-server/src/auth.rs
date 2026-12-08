use crate::{AppState, error::ApiError};
use axum::{extract::FromRequestParts, http::request::Parts};
use jsonwebtoken::{DecodingKey, EncodingKey, Header, Validation, decode, encode};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Serialize, Deserialize)]
struct Claims { sub: Uuid, exp: usize }

const TOKEN_TTL_SECS: usize = 60 * 60 * 24 * 7;

pub fn issue_token(secret: &str, user: Uuid) -> anyhow::Result<String> {
    let exp = chrono::Utc::now().timestamp() as usize + TOKEN_TTL_SECS;
    Ok(encode(&Header::default(), &Claims { sub: user, exp }, &EncodingKey::from_secret(secret.as_bytes()))?)
}

pub fn verify_token(secret: &str, token: &str) -> Option<Uuid> {
    decode::<Claims>(token, &DecodingKey::from_secret(secret.as_bytes()), &Validation::default()).ok().map(|d| d.claims.sub)
}

/// Authenticated caller; rejects with 401 when the bearer token is missing or invalid.
pub struct AuthUser(pub Uuid);

impl FromRequestParts<AppState> for AuthUser {
    type Rejection = ApiError;
    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        let token = parts.headers.get("authorization").and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer ")).ok_or_else(ApiError::unauthorized)?;
        verify_token(&state.config.jwt_secret, token).map(AuthUser).ok_or_else(ApiError::unauthorized)
    }
}

/// Like AuthUser but anonymous callers are allowed (public catalog reads); a bad token is still rejected.
pub struct OptionalUser(pub Option<Uuid>);

impl FromRequestParts<AppState> for OptionalUser {
    type Rejection = ApiError;
    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        match parts.headers.get("authorization").and_then(|v| v.to_str().ok()) {
            None => Ok(OptionalUser(None)),
            Some(v) => v.strip_prefix("Bearer ").and_then(|t| verify_token(&state.config.jwt_secret, t)).map(|u| OptionalUser(Some(u))).ok_or_else(ApiError::unauthorized),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn token_roundtrip_and_tamper() {
        let id = Uuid::new_v4();
        let t = issue_token("s3cret", id).unwrap();
        assert_eq!(verify_token("s3cret", &t), Some(id));
        assert_eq!(verify_token("other", &t), None);
    }
}
