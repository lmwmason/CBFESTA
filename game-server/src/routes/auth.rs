use crate::{AppState, auth::{AuthUser, issue_token}, error::{ApiError, ApiResult}};
use axum::{Json, Router, extract::State, http::HeaderMap, routing::{get, patch, post}};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::types::Json as SqlJson;
use uuid::Uuid;

const EMAIL_DOMAIN: &str = "cbfesta.local";

pub fn router() -> Router<AppState> {
    Router::new().route("/auth/register", post(register)).route("/auth/login", post(login)).route("/me", get(me).patch(update_me))
}

fn client_ip(h: &HeaderMap) -> String {
    h.get("x-forwarded-for").and_then(|v| v.to_str().ok()).and_then(|v| v.split(',').next()).map(|v| v.trim().to_string()).unwrap_or_else(|| "unknown".into())
}

// Keyed by ip + login id, not ip alone: a whole school shares one NAT address and must not lock itself out.
fn limit(s: &AppState, h: &HeaderMap, id: &str) -> ApiResult<()> {
    if s.auth_limiter.allow(&format!("{}|{}", client_ip(h), id.trim().to_lowercase())) { Ok(()) } else { Err(ApiError(axum::http::StatusCode::TOO_MANY_REQUESTS, "요청이 너무 많아요. 잠시 후 다시 시도해 주세요.".into())) }
}

/// bcrypt runs on the blocking pool behind a semaphore so a login rush cannot stall the async runtime.
async fn hash_blocking(s: &AppState, password: String) -> ApiResult<String> {
    let _slot = s.hash_slots.acquire().await.map_err(|_| ApiError::bad("서버가 바빠요."))?;
    tokio::task::spawn_blocking(move || bcrypt::hash(password, 10)).await.ok().and_then(Result::ok).ok_or_else(|| ApiError::bad("비밀번호를 처리하지 못했습니다."))
}

async fn verify_blocking(s: &AppState, password: String, hash: String) -> bool {
    let Ok(_slot) = s.hash_slots.acquire().await else { return false };
    tokio::task::spawn_blocking(move || bcrypt::verify(password, &hash).unwrap_or(false)).await.unwrap_or(false)
}

fn valid_login_id(id: &str) -> bool {
    (3..=20).contains(&id.len()) && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}
fn valid_student_number(n: &str) -> bool {
    n.len() == 4 && n.chars().all(|c| c.is_ascii_digit()) && !n.starts_with('0')
}

#[derive(Deserialize)]
struct Register { id: String, password: String, name: String, #[serde(rename = "studentNumber")] student_number: Option<String>, #[serde(rename = "accountType")] account_type: String }

async fn register(State(s): State<AppState>, headers: HeaderMap, Json(b): Json<Register>) -> ApiResult<(axum::http::StatusCode, Json<Value>)> {
    limit(&s, &headers, &b.id)?;
    let id = b.id.trim().to_lowercase();
    let name = b.name.trim();
    let pw_len = b.password.chars().count();
    if !valid_login_id(&id) { return Err(ApiError::bad("아이디는 영문, 숫자, -, _ 3~20자로 입력해 주세요.")); }
    if !(8..=72).contains(&pw_len) { return Err(ApiError::bad("비밀번호는 8~72자로 입력해 주세요.")); }
    if name.is_empty() || name.chars().count() > 40 { return Err(ApiError::bad("이름을 확인해 주세요.")); }
    if b.account_type != "student" && b.account_type != "teacher" { return Err(ApiError::bad("계정 유형을 확인해 주세요.")); }
    let number = b.student_number.as_deref().map(str::trim).filter(|_| b.account_type == "student");
    if b.account_type == "student" && !number.is_some_and(valid_student_number) { return Err(ApiError::bad("학번 4자리를 입력해 주세요. 예: 2309")); }

    let hash = hash_blocking(&s, b.password.clone()).await?;
    let meta = json!({ "full_name": name, "login_id": id, "student_number": number, "account_type": b.account_type });
    let row: Result<Uuid, sqlx::Error> = sqlx::query_scalar(
        "insert into auth.users(id, email, encrypted_password, email_confirmed_at, raw_user_meta_data) values (gen_random_uuid(), $1, $2, now(), $3) returning id")
        .bind(format!("{id}@{EMAIL_DOMAIN}")).bind(hash).bind(SqlJson(meta)).fetch_one(&s.pool).await;
    match row {
        Ok(user) => Ok((axum::http::StatusCode::CREATED, Json(json!({ "userId": user })))),
        Err(sqlx::Error::Database(e)) if e.is_unique_violation() => Err(ApiError::conflict("이미 사용 중인 아이디 또는 학번입니다.")),
        Err(e) => Err(e.into()),
    }
}

#[derive(Deserialize)]
struct Login { id: String, password: String }

async fn login(State(s): State<AppState>, headers: HeaderMap, Json(b): Json<Login>) -> ApiResult<Json<Value>> {
    limit(&s, &headers, &b.id)?;
    let email = format!("{}@{EMAIL_DOMAIN}", b.id.trim().to_lowercase());
    let row: Option<(Uuid, Option<String>)> = sqlx::query_as("select id, encrypted_password from auth.users where email = $1 and deleted_at is null")
        .bind(email).fetch_optional(&s.pool).await?;
    // Same message for unknown user and bad password so ids cannot be enumerated.
    let bad = || ApiError(axum::http::StatusCode::UNAUTHORIZED, "아이디 또는 비밀번호가 올바르지 않습니다.".into());
    let (user, hash) = row.ok_or_else(bad)?;
    if !verify_blocking(&s, b.password, hash.unwrap_or_default()).await { return Err(bad()); }
    let token = issue_token(&s.config.jwt_secret, user).map_err(|_| ApiError::bad("토큰을 발급하지 못했습니다."))?;
    Ok(Json(json!({ "token": token, "userId": user })))
}

/// Profile, festival memberships and per-festival roles in one round trip.
async fn me(State(s): State<AppState>, AuthUser(user): AuthUser) -> ApiResult<Json<Value>> {
    let SqlJson(v): SqlJson<Value> = sqlx::query_scalar(
        "select jsonb_build_object(
           'id', u.id, 'email', u.email, 'user_metadata', u.raw_user_meta_data,
           'profile', (select to_jsonb(p) from public.profiles p where p.id = u.id),
           'memberships', coalesce((select jsonb_agg(to_jsonb(m) || jsonb_build_object('festivals', to_jsonb(f)) order by m.created_at)
              from public.festival_members m join public.festivals f on f.id = m.festival_id where m.user_id = u.id), '[]'),
           'roles', coalesce((select jsonb_agg(jsonb_build_object('festival_id', r.festival_id, 'role', r.role))
              from public.festival_member_roles r where r.user_id = u.id), '[]'))
         from auth.users u where u.id = $1")
        .bind(user).fetch_one(&s.pool).await?;
    Ok(Json(v))
}

#[derive(Deserialize)]
struct Patch { name: Option<String>, #[serde(rename = "avatarUrl")] avatar_url: Option<String>, password: Option<String> }

async fn update_me(State(s): State<AppState>, AuthUser(user): AuthUser, Json(b): Json<Patch>) -> ApiResult<Json<Value>> {
    let mut meta = serde_json::Map::new();
    if let Some(name) = b.name.as_deref().map(str::trim) {
        if name.is_empty() || name.chars().count() > 40 { return Err(ApiError::bad("이름을 확인해 주세요.")); }
        meta.insert("full_name".into(), json!(name));
    }
    if let Some(url) = &b.avatar_url {
        if url.len() > 500 { return Err(ApiError::bad("이미지 주소가 너무 길어요.")); }
        meta.insert("avatar_url".into(), json!(url));
    }
    let hash = match &b.password {
        Some(p) if !(8..=72).contains(&p.chars().count()) => return Err(ApiError::bad("비밀번호는 8~72자로 입력해 주세요.")),
        Some(p) => Some(hash_blocking(&s, p.clone()).await?),
        None => None,
    };
    // Updating raw_user_meta_data fires the existing trigger that keeps public.profiles in sync.
    sqlx::query("update auth.users set raw_user_meta_data = raw_user_meta_data || $2::jsonb, encrypted_password = coalesce($3, encrypted_password), updated_at = now() where id = $1")
        .bind(user).bind(SqlJson(Value::Object(meta))).bind(hash).execute(&s.pool).await?;
    Ok(Json(json!({ "ok": true })))
}
