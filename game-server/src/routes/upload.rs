//! Public image uploads (replaces Supabase Storage). Paths are validated per bucket and permission-checked as the user.
use crate::{AppState, auth::AuthUser, db::begin_as, error::{ApiError, ApiResult}};
use axum::{Json, Router, body::Bytes, extract::{DefaultBodyLimit, Query, State}, http::HeaderMap, routing::post};
use serde::Deserialize;
use serde_json::{Value, json};

pub fn router() -> Router<AppState> { Router::new().route("/upload", post(upload).layer(DefaultBodyLimit::max(10 * 1024 * 1024 + 1024))) }

#[derive(Deserialize)]
struct Target { bucket: String, path: String }

const MIMES: [&str; 4] = ["image/png", "image/jpeg", "image/webp", "image/svg+xml"];

fn safe_segment(s: &str) -> bool { !s.is_empty() && s.len() <= 80 && !s.starts_with('.') && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')) }

/// Splits "a/b/c.png" and rejects traversal, empty parts and odd characters.
fn parts(path: &str) -> Option<Vec<&str>> {
    let p: Vec<&str> = path.split('/').collect();
    (p.len() >= 2 && p.len() <= 4 && p.iter().all(|s| safe_segment(s))).then_some(p)
}

async fn upload(State(s): State<AppState>, AuthUser(u): AuthUser, Query(t): Query<Target>, headers: HeaderMap, body: Bytes) -> ApiResult<Json<Value>> {
    let mime = headers.get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("");
    if !MIMES.contains(&mime) { return Err(ApiError::bad("PNG, JPG, WEBP, SVG 이미지만 업로드할 수 있습니다.")); }
    let limit = if t.bucket == "booth-assets" { 10 * 1024 * 1024 } else { 5 * 1024 * 1024 };
    if body.is_empty() || body.len() > limit { return Err(ApiError::bad(format!("파일은 {}MB 이하여야 합니다.", limit / 1_048_576))); }
    let p = parts(&t.path).ok_or_else(|| ApiError::bad("잘못된 파일 경로예요."))?;
    let allowed = match t.bucket.as_str() {
        "avatars" | "cat-sightings" => p[0] == u.to_string(),
        "team-logos" | "booth-assets" => {
            let id: i64 = p.get(1).and_then(|v| v.parse().ok()).ok_or_else(|| ApiError::bad("잘못된 파일 경로예요."))?;
            let f = if t.bucket == "team-logos" { "private.can_manage_team" } else { "private.can_manage_booth" };
            let mut tx = begin_as(&s.pool, Some(u)).await?;
            // audited: function name is one of two literals above, the id is bound.
            sqlx::query_scalar::<_, bool>(sqlx::AssertSqlSafe(format!("select {f}($1)"))).bind(id).fetch_one(&mut *tx).await.unwrap_or(false)
        }
        _ => return Err(ApiError::bad("알 수 없는 저장소예요.")),
    };
    if !allowed { return Err(ApiError::forbidden()); }
    let file = std::path::Path::new(&s.config.upload_dir).join(&t.bucket).join(p.join("/"));
    if let Some(dir) = file.parent() { tokio::fs::create_dir_all(dir).await.map_err(|_| ApiError::bad("저장하지 못했어요."))?; }
    tokio::fs::write(&file, &body).await.map_err(|_| ApiError::bad("저장하지 못했어요."))?;
    Ok(Json(json!({ "url": format!("{}/files/{}/{}", s.config.public_url, t.bucket, t.path) })))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_traversal_and_odd_paths() {
        for bad in ["../etc/passwd", "a/../b", "/abs/x.png", "a//b.png", ".hidden/x.png", "a/b c.png", "only-one", "a/b/c/d/e.png"] { assert!(parts(bad).is_none(), "{bad}"); }
        assert_eq!(parts("1/2/logo.png"), Some(vec!["1", "2", "logo.png"]));
    }
}
