//! 고양이 목격 제보: 참가자가 사진을 올리면 운영진이 확인하고 +100점 (기획서 VII 지진 C-3).
use crate::{AppState, auth::AuthUser, error::{ApiError, ApiResult}, game::service::*};
use axum::{Json, Router, extract::{Path, State}, routing::{get, post}};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::Row;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/game/cat-sighting", get(mine).post(submit))
        .route("/game/admin/{f}/cat-sightings", get(pending))
        .route("/game/admin/{f}/cat-sightings/{id}", post(review))
}

#[derive(Deserialize)]
struct SightingBody { image_url: String, note: Option<String> }

/// Own pending/approved reports, so the student sees what happened to a photo.
async fn mine(State(s): State<AppState>, AuthUser(user): AuthUser) -> ApiResult<Json<Value>> {
    let rows = sqlx::query("select id, status, note, image_url, created_at from public.cat_sightings where user_id = $1 order by id desc limit 20").bind(user).fetch_all(&s.pool).await?;
    Ok(Json(json!(rows.iter().map(|r| json!({ "id": r.get::<i64, _>(0), "status": r.get::<String, _>(1), "note": r.get::<String, _>(2), "image_url": r.get::<String, _>(3), "created_at": r.get::<chrono::DateTime<chrono::Utc>, _>(4) })).collect::<Vec<_>>())))
}

async fn submit(State(s): State<AppState>, AuthUser(user): AuthUser, Json(b): Json<SightingBody>) -> ApiResult<Json<Value>> {
    let me = me_team(&s.pool, user).await?;
    // Only the student's own uploaded photos: a link elsewhere would send the reviewer off-site or reuse someone else's photo.
    if !b.image_url.starts_with(&format!("{}/files/cat-sightings/{user}/", s.config.public_url)) || b.image_url.len() > 300 { return Err(ApiError::bad("사진을 다시 올려 주세요.")); }
    let note: String = b.note.unwrap_or_default().chars().take(200).collect();
    // Anyone can upload, so cap pending reports per student instead of letting one person flood the queue.
    let pending: i64 = sqlx::query_scalar("select count(*) from public.cat_sightings where user_id = $1 and status = 'pending'").bind(user).fetch_one(&s.pool).await?;
    if pending >= 3 { return Err(ApiError::bad("확인 중인 제보가 3개예요. 운영진 확인 뒤에 더 올릴 수 있어요.")); }
    let id: i64 = sqlx::query_scalar("insert into public.cat_sightings(festival_id, team_id, user_id, image_url, note) values ($1,$2,$3,$4,$5) returning id")
        .bind(me.festival).bind(me.team).bind(user).bind(&b.image_url).bind(&note).fetch_one(&s.pool).await?;
    Ok(Json(json!({ "id": id })))
}

async fn pending(State(s): State<AppState>, AuthUser(u): AuthUser, Path(f): Path<i64>) -> ApiResult<Json<Value>> {
    require_admin(&s.pool, u, f).await?;
    let rows = sqlx::query("select c.id, c.image_url, c.note, c.created_at, t.name, coalesce(p.display_name, '') from public.cat_sightings c
                            join public.teams t on t.id = c.team_id left join public.profiles p on p.id = c.user_id
                            where c.festival_id = $1 and c.status = 'pending' order by c.id limit 100").bind(f).fetch_all(&s.pool).await?;
    Ok(Json(json!(rows.iter().map(|r| json!({ "id": r.get::<i64, _>(0), "image_url": r.get::<String, _>(1), "note": r.get::<String, _>(2),
        "created_at": r.get::<chrono::DateTime<chrono::Utc>, _>(3), "team": r.get::<String, _>(4), "student": r.get::<String, _>(5) })).collect::<Vec<_>>())))
}

#[derive(Deserialize)]
struct ReviewBody { approve: bool }

async fn review(State(s): State<AppState>, AuthUser(u): AuthUser, Path((f, id)): Path<(i64, i64)>, Json(b): Json<ReviewBody>) -> ApiResult<Json<Value>> {
    require_admin(&s.pool, u, f).await?;
    let mut tx = s.pool.begin().await?;
    // The status change is the lock: a double click on "승인" pays once.
    let r = sqlx::query("update public.cat_sightings set status = $3, reviewed_by = $4 where id = $1 and festival_id = $2 and status = 'pending' returning team_id, user_id")
        .bind(id).bind(f).bind(if b.approve { "approved" } else { "rejected" }).bind(u).fetch_optional(&mut *tx).await?
        .ok_or_else(|| ApiError::conflict("이미 처리된 제보예요."))?;
    if b.approve { award(&mut tx, r.get(0), 100, "cat_sighting", Some(id), "고양이 목격 제보", Some(u), Some(r.get(1)), Some("고양이 목격 제보가 확인됐어요! +100점".into())).await?; }
    tx.commit().await?;
    Ok(Json(json!({ "ok": true })))
}
