//! Ports of the old Edge Functions and RPC calls. Functions open to signed-in users run under that user's role;
//! the service-only ones (queue, QR) receive the verified user id as `actor`, exactly like the Edge Functions did.
use crate::{AppState, auth::{AuthUser, OptionalUser}, db::{begin_as, map_db_error}, error::{ApiError, ApiResult}, game::service};
use axum::{Json, Router, extract::{Path, State}, routing::{get, post}};
use serde::Deserialize;
use serde_json::Value;
use sqlx::types::Json as SqlJson;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/rpc/lookup-student", post(lookup_student))
        .route("/rpc/assign-teams", post(assign_teams))
        .route("/rpc/team-branding", post(team_branding))
        .route("/rpc/set-captain", post(set_captain))
        .route("/rpc/purchase-ad", post(purchase_ad))
        .route("/rpc/personal-leaderboard/{festival}", get(personal_leaderboard))
        .route("/queue/join", post(queue_join))
        .route("/qr/redeem", post(qr_redeem))
        .route("/qr/create", post(qr_create))
}

/// "Already ..." from the SQL functions is a duplicate, everything else a bad request (matches the old 409/400 split).
fn rpc_error(e: sqlx::Error) -> ApiError {
    if let sqlx::Error::Database(d) = &e { if d.message().contains("Already") { return ApiError::conflict(d.message().to_string()); } }
    map_db_error(e)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Lookup { student_number: String }

async fn lookup_student(State(s): State<AppState>, AuthUser(u): AuthUser, Json(b): Json<Lookup>) -> ApiResult<Json<Value>> {
    let mut tx = begin_as(&s.pool, Some(u)).await?;
    let SqlJson(v): SqlJson<Value> = sqlx::query_scalar("select coalesce(jsonb_agg(to_jsonb(f)), '[]'::jsonb) from public.lookup_student_by_number($1) f")
        .bind(b.student_number.trim()).fetch_one(&mut *tx).await.map_err(rpc_error)?;
    tx.commit().await?;
    Ok(Json(v.get(0).cloned().unwrap_or(Value::Null)))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Assign { festival_id: i64, desired_team_size: Option<i32> }

async fn assign_teams(State(s): State<AppState>, AuthUser(u): AuthUser, Json(b): Json<Assign>) -> ApiResult<Json<Value>> {
    let mut tx = begin_as(&s.pool, Some(u)).await?;
    let SqlJson(v): SqlJson<Value> = sqlx::query_scalar("select coalesce(jsonb_agg(to_jsonb(f)), '[]'::jsonb) from public.assign_unassigned_students_to_teams($1, $2) f")
        .bind(b.festival_id).bind(b.desired_team_size).fetch_one(&mut *tx).await.map_err(rpc_error)?;
    tx.commit().await?;
    Ok(Json(v.get(0).cloned().unwrap_or(Value::Null)))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Branding { team_id: i64, name: String, primary_color: String, logo_url: Option<String> }

async fn team_branding(State(s): State<AppState>, AuthUser(u): AuthUser, Json(b): Json<Branding>) -> ApiResult<Json<Value>> {
    let mut tx = begin_as(&s.pool, Some(u)).await?;
    let SqlJson(v): SqlJson<Value> = sqlx::query_scalar("select to_jsonb(f) from public.update_team_branding($1, $2, $3, $4) f")
        .bind(b.team_id).bind(b.name.trim()).bind(&b.primary_color).bind(&b.logo_url).fetch_one(&mut *tx).await.map_err(rpc_error)?;
    tx.commit().await?;
    Ok(Json(v))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Captain { team_id: i64, user_id: uuid::Uuid }

async fn set_captain(State(s): State<AppState>, AuthUser(u): AuthUser, Json(b): Json<Captain>) -> ApiResult<Json<Value>> {
    let mut tx = begin_as(&s.pool, Some(u)).await?;
    sqlx::query("select public.set_team_captain($1, $2)").bind(b.team_id).bind(b.user_id).execute(&mut *tx).await.map_err(rpc_error)?;
    tx.commit().await?;
    Ok(Json(Value::Bool(true)))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Ad { booth_id: i64, minutes: i32, image_url: Option<String> }

async fn purchase_ad(State(s): State<AppState>, AuthUser(u): AuthUser, Json(b): Json<Ad>) -> ApiResult<Json<Value>> {
    let mut tx = begin_as(&s.pool, Some(u)).await?;
    let SqlJson(v): SqlJson<Value> = sqlx::query_scalar("select to_jsonb(f) from public.purchase_booth_ad($1, $2, $3) f")
        .bind(b.booth_id).bind(b.minutes).bind(&b.image_url).fetch_one(&mut *tx).await.map_err(rpc_error)?;
    tx.commit().await?;
    Ok(Json(v))
}

async fn personal_leaderboard(State(s): State<AppState>, user: OptionalUser, Path(festival): Path<i64>) -> ApiResult<Json<Value>> {
    let mut tx = begin_as(&s.pool, user.0).await?;
    let SqlJson(v): SqlJson<Value> = sqlx::query_scalar("select coalesce(jsonb_agg(to_jsonb(f)), '[]'::jsonb) from public.get_personal_leaderboard($1) f")
        .bind(festival).fetch_one(&mut *tx).await.map_err(rpc_error)?;
    tx.commit().await?;
    Ok(Json(v))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Join { booth_id: i64, #[serde(default)] companion_numbers: Vec<String> }

async fn queue_join(State(s): State<AppState>, AuthUser(u): AuthUser, Json(b): Json<Join>) -> ApiResult<Json<Value>> {
    let companions: Vec<String> = b.companion_numbers.iter().map(|c| c.trim().to_string()).filter(|c| !c.is_empty()).take(19).collect();
    let SqlJson(v): SqlJson<Value> = sqlx::query_scalar("select to_jsonb(f) from public.join_queue_for_actor($1, $2, $3) f")
        .bind(u).bind(b.booth_id).bind(&companions).fetch_one(&s.pool).await.map_err(rpc_error)?;
    Ok(Json(v))
}

#[derive(Deserialize)]
struct Redeem { code: String }

async fn qr_redeem(State(s): State<AppState>, AuthUser(u): AuthUser, Json(b): Json<Redeem>) -> ApiResult<Json<Value>> {
    if b.code.len() < 16 || b.code.len() > 200 { return Err(ApiError::bad("Invalid QR code")); }
    let mut tx = s.pool.begin().await?;
    let SqlJson(v): SqlJson<Value> = sqlx::query_scalar("select public.redeem_qr_for_actor($1, $2)").bind(u).bind(&b.code).fetch_one(&mut *tx).await.map_err(rpc_error)?;
    if v["type"] == "checkin" {
        // The check-in row was just written in this transaction; score it under the game rules.
        let row: Option<(i64, i64)> = sqlx::query_as("select festival_id, booth_id from public.checkins where user_id = $1 order by id desc limit 1").bind(u).fetch_optional(&mut *tx).await?;
        if let Some((festival, booth)) = row { service::on_checkin(&mut tx, festival, booth, u).await?; }
    }
    tx.commit().await?;
    Ok(Json(v))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateQr { festival_id: i64, booth_id: Option<i64>, program_id: Option<i64>, label: Option<String> }

async fn qr_create(State(s): State<AppState>, AuthUser(u): AuthUser, Json(b): Json<CreateQr>) -> ApiResult<Json<Value>> {
    let code: String = sqlx::query_scalar("select public.create_qr_code_for_actor($1, $2, $3, $4, $5)")
        .bind(u).bind(b.festival_id).bind(b.booth_id).bind(b.program_id).bind(b.label.as_deref().unwrap_or("QR")).fetch_one(&s.pool).await.map_err(|e| match rpc_error(e) { ApiError(axum::http::StatusCode::BAD_REQUEST, m) => ApiError(axum::http::StatusCode::FORBIDDEN, m), other => other })?;
    Ok(Json(serde_json::json!({ "code": code })))
}
