//! Operator-facing game API: setup, phases, manual scoring, QR printing, final judgement.
use crate::{AppState, auth::AuthUser, error::{ApiError, ApiResult}, game::{ending::{self, Choice, Ending, Kingdom}, seed, service::*}};
use axum::{Json, Router, extract::{Path, State}, routing::{get, post}};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/game/admin/{f}/overview", get(overview))
        .route("/game/admin/{f}/seed", post(seed_game))
        .route("/game/admin/{f}/kingdoms", post(kingdoms))
        .route("/game/admin/{f}/phase", post(set_phase))
        .route("/game/admin/{f}/adjust", post(adjust))
        .route("/game/admin/{f}/gauge", post(set_gauge))
        .route("/game/admin/{f}/egg-active", post(egg_active))
        .route("/game/admin/{f}/dusk/start", post(dusk_start))
        .route("/game/admin/{f}/dusk/end", post(dusk_end))
        .route("/game/admin/{f}/final/open", post(final_open))
        .route("/game/admin/{f}/resolve", post(resolve))
        .route("/game/admin/{f}/force-complete", post(force_complete))
        .route("/game/admin/{f}/qr", get(qr_list).post(qr_create))
        .route("/game/admin/{f}/egg", post(egg))
        .route("/game/admin/{f}/missions/{id}", get(mission_get).put(mission_put))
        .route("/game/admin/{f}/papers", get(papers_get))
        .route("/game/admin/{f}/papers/{n}", axum::routing::put(paper_put))
        .route("/game/spotlight", post(spotlight))
}

async fn overview(State(s): State<AppState>, AuthUser(u): AuthUser, Path(f): Path<i64>) -> ApiResult<Json<Value>> {
    require_admin(&s.pool, u, f).await?;
    let state = sqlx::query("select phase, started_at, dusk_done, final_deadline, gauge_offset, easter_egg_active, ending from public.game_state where festival_id = $1").bind(f).fetch_optional(&s.pool).await?;
    let teams = sqlx::query("select t.id, t.name, t.kingdom_key, t.score, coalesce(k.truth_unlocked,false), coalesce(k.autonomy_met,false), k.final_choice,
                                    (select count(*) from public.team_members m where m.team_id = t.id),
                                    (select count(*) from public.mission_progress p where p.team_id = t.id and p.status = 'done')
                             from public.teams t left join public.kingdom_state k on k.team_id = t.id where t.festival_id = $1 order by t.score desc, t.id").bind(f).fetch_all(&s.pool).await?;
    let missions = sqlx::query("select id, kingdom_key, seq, title, kind, (kind <> 'quiz' or jsonb_array_length(coalesce(secret_config->'answers', '[]')) > 0) from public.missions where festival_id = $1 order by kingdom_key, seq").bind(f).fetch_all(&s.pool).await?;
    Ok(Json(json!({
        "missions": missions.iter().map(|m| json!({ "id": m.get::<i64, _>(0), "key": m.get::<String, _>(1), "seq": m.get::<i32, _>(2), "title": m.get::<String, _>(3), "kind": m.get::<String, _>(4), "ready": m.get::<bool, _>(5) })).collect::<Vec<_>>(),
        "game": state.as_ref().map(|r| json!({ "phase": r.get::<String, _>(0), "started_at": r.get::<Option<DateTime<Utc>>, _>(1), "dusk_done": r.get::<bool, _>(2), "final_deadline": r.get::<Option<DateTime<Utc>>, _>(3),
                                               "gauge_offset": r.get::<f64, _>(4), "easter_egg_active": r.get::<bool, _>(5), "ending": r.get::<Option<Value>, _>(6) })),
        "gauge": gauge(&s.pool, f).await?,
        "teams": teams.iter().map(|t| json!({ "id": t.get::<i64, _>(0), "name": t.get::<String, _>(1), "key": t.get::<Option<String>, _>(2), "score": t.get::<i64, _>(3),
            "truth": t.get::<bool, _>(4), "autonomy": t.get::<bool, _>(5), "final_choice": t.get::<Option<String>, _>(6), "members": t.get::<i64, _>(7), "missions_done": t.get::<i64, _>(8) })).collect::<Vec<_>>(),
    })))
}

async fn seed_game(State(s): State<AppState>, AuthUser(u): AuthUser, Path(f): Path<i64>) -> ApiResult<Json<Value>> {
    require_admin(&s.pool, u, f).await?;
    let mut tx = s.pool.begin().await?;
    sqlx::query("insert into public.game_state(festival_id) values ($1) on conflict do nothing").bind(f).execute(&mut *tx).await?;
    let missions = seed::missions();
    for m in &missions {
        sqlx::query("insert into public.missions(festival_id, kingdom_key, seq, title, kind, points, required_players, location, hint, intro_text, outro_text, public_config, secret_config)
                     values ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13)
                     on conflict (festival_id, kingdom_key, seq) do update set title = excluded.title, kind = excluded.kind, points = excluded.points, required_players = excluded.required_players,
                       location = excluded.location, hint = excluded.hint, intro_text = excluded.intro_text, outro_text = excluded.outro_text, public_config = excluded.public_config, secret_config = excluded.secret_config")
            .bind(f).bind(m.key).bind(m.seq).bind(m.title).bind(m.kind).bind(m.points).bind(m.players).bind(m.location).bind(m.hint).bind(m.intro).bind(m.outro).bind(&m.public).bind(&m.secret).execute(&mut *tx).await?;
    }
    for (n, text, lang, ko) in seed::PAPERS {
        sqlx::query("insert into public.dusk_papers(festival_id, number, foreign_text, language, answer_ko) values ($1,$2,$3,$4,$5)
                     on conflict (festival_id, number) do update set foreign_text = excluded.foreign_text, language = excluded.language, answer_ko = excluded.answer_ko")
            .bind(f).bind(n).bind(text).bind(lang).bind(ko).execute(&mut *tx).await?;
    }
    sqlx::query("insert into public.kingdom_state(team_id) select id from public.teams where festival_id = $1 and kingdom_key is not null on conflict do nothing").bind(f).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(Json(json!({ "missions": missions.len(), "papers": seed::PAPERS.len() })))
}

#[derive(Deserialize)]
struct Assign { team_id: i64, key: Option<String> }
#[derive(Deserialize)]
struct KingdomsBody { assign: Vec<Assign> }

async fn kingdoms(State(s): State<AppState>, AuthUser(u): AuthUser, Path(f): Path<i64>, Json(b): Json<KingdomsBody>) -> ApiResult<Json<Value>> {
    require_admin(&s.pool, u, f).await?;
    if b.assign.iter().any(|a| a.key.as_deref().is_some_and(|k| !matches!(k, "A" | "B" | "C"))) { return Err(ApiError::bad("왕국 키는 A, B, C 중 하나예요.")); }
    let mut tx = s.pool.begin().await?;
    // Clear first so swapping A and B in one request never trips the unique index.
    sqlx::query("update public.teams set kingdom_key = null where festival_id = $1 and id = any($2)").bind(f).bind(b.assign.iter().map(|a| a.team_id).collect::<Vec<_>>()).execute(&mut *tx).await?;
    for a in &b.assign {
        let n = sqlx::query("update public.teams set kingdom_key = $3 where id = $1 and festival_id = $2").bind(a.team_id).bind(f).bind(&a.key).execute(&mut *tx).await;
        match n { Err(sqlx::Error::Database(e)) if e.is_unique_violation() => return Err(ApiError::conflict("같은 왕국 키를 두 팀에 줄 수 없어요.")), r => { r?; } }
    }
    sqlx::query("insert into public.kingdom_state(team_id) select id from public.teams where festival_id = $1 and kingdom_key is not null on conflict do nothing").bind(f).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
struct PhaseBody { phase: String }

async fn set_phase(State(s): State<AppState>, AuthUser(u): AuthUser, Path(f): Path<i64>, Json(b): Json<PhaseBody>) -> ApiResult<Json<Value>> {
    require_admin(&s.pool, u, f).await?;
    if !matches!(b.phase.as_str(), "opening" | "free" | "final") { return Err(ApiError::bad("dusk와 ended는 전용 기능으로 전환해요.")); }
    // The gauge clock starts the first time the game goes live.
    let n = sqlx::query("update public.game_state set phase = $2, started_at = case when $2 = 'free' then coalesce(started_at, now()) else started_at end, updated_at = now() where festival_id = $1 and phase <> 'ended'")
        .bind(f).bind(&b.phase).execute(&s.pool).await?.rows_affected();
    if n == 0 { return Err(ApiError::bad("게임이 준비되지 않았거나 이미 종료됐어요.")); }
    Ok(Json(json!({ "phase": b.phase })))
}

#[derive(Deserialize)]
struct AdjustBody { team_id: i64, points: i32, reason: Option<String> }

async fn adjust(State(s): State<AppState>, AuthUser(u): AuthUser, Path(f): Path<i64>, Json(b): Json<AdjustBody>) -> ApiResult<Json<Value>> {
    require_admin(&s.pool, u, f).await?;
    if b.points == 0 || b.points.abs() > 100_000 { return Err(ApiError::bad("점수는 0이 아닌 ±100000 이내로 입력해 주세요.")); }
    let mut tx = s.pool.begin().await?;
    let ok: bool = sqlx::query_scalar("select exists(select 1 from public.teams where id = $1 and festival_id = $2)").bind(b.team_id).bind(f).fetch_one(&mut *tx).await?;
    if !ok { return Err(ApiError::bad("없는 팀이에요.")); }
    award(&mut tx, b.team_id, b.points, "admin_adjustment", None, b.reason.as_deref().unwrap_or("수동 조정"), Some(u), None, None).await?;
    tx.commit().await?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
struct GaugeBody { offset: f64 }

async fn set_gauge(State(s): State<AppState>, AuthUser(u): AuthUser, Path(f): Path<i64>, Json(b): Json<GaugeBody>) -> ApiResult<Json<Value>> {
    require_admin(&s.pool, u, f).await?;
    if !b.offset.is_finite() || b.offset.abs() > 1000.0 { return Err(ApiError::bad("게이지 보정값을 확인해 주세요.")); }
    sqlx::query("update public.game_state set gauge_offset = $2, updated_at = now() where festival_id = $1").bind(f).bind(b.offset).execute(&s.pool).await?;
    Ok(Json(json!({ "gauge": gauge(&s.pool, f).await? })))
}

#[derive(Deserialize)]
struct ActiveBody { active: bool }

async fn egg_active(State(s): State<AppState>, AuthUser(u): AuthUser, Path(f): Path<i64>, Json(b): Json<ActiveBody>) -> ApiResult<Json<Value>> {
    require_admin(&s.pool, u, f).await?;
    sqlx::query("update public.game_state set easter_egg_active = $2, updated_at = now() where festival_id = $1").bind(f).bind(b.active).execute(&s.pool).await?;
    Ok(Json(json!({ "easter_egg_active": b.active })))
}

async fn dusk_start(State(s): State<AppState>, AuthUser(u): AuthUser, Path(f): Path<i64>) -> ApiResult<Json<Value>> {
    require_admin(&s.pool, u, f).await?;
    let mut tx = s.pool.begin().await?;
    let n = sqlx::query("update public.game_state set phase = 'dusk', updated_at = now() where festival_id = $1 and phase = 'free' and not dusk_done").bind(f).execute(&mut *tx).await?.rows_affected();
    if n == 0 { return Err(ApiError::bad("자유 진행 중이고 아직 황혼의 시간을 하지 않았을 때만 시작할 수 있어요.")); }
    event(&mut tx, f, None, "dusk", "황혼의 시간이 시작됐어요! 사름터로 모여 주세요.").await?;
    tx.commit().await?;
    Ok(Json(json!({ "phase": "dusk" })))
}

/// 황혼의 시간 종료: 찾은 종이가 많은 순서대로 500 / 300 / 100점 (동점은 먼저 찾은 쪽).
async fn dusk_end(State(s): State<AppState>, AuthUser(u): AuthUser, Path(f): Path<i64>) -> ApiResult<Json<Value>> {
    require_admin(&s.pool, u, f).await?;
    let mut tx = s.pool.begin().await?;
    let n = sqlx::query("update public.game_state set phase = 'free', dusk_done = true, updated_at = now() where festival_id = $1 and phase = 'dusk'").bind(f).execute(&mut *tx).await?.rows_affected();
    if n == 0 { return Err(ApiError::bad("황혼의 시간이 진행 중이 아니에요.")); }
    let ranked: Vec<i64> = sqlx::query_scalar("select claimed_by_team from public.dusk_papers where festival_id = $1 and claimed_by_team is not null group by claimed_by_team order by count(*) desc, min(claimed_at) limit 3").bind(f).fetch_all(&mut *tx).await?;
    for (team, pts) in ranked.iter().zip([500, 300, 100]) {
        award(&mut tx, *team, pts, "dusk", None, "황혼의 시간 순위", Some(u), None, Some(format!("황혼의 시간 결과! +{pts}점"))).await?;
    }
    tx.commit().await?;
    Ok(Json(json!({ "ranked": ranked })))
}

#[derive(Deserialize)]
struct FinalBody { deadline: DateTime<Utc> }

async fn final_open(State(s): State<AppState>, AuthUser(u): AuthUser, Path(f): Path<i64>, Json(b): Json<FinalBody>) -> ApiResult<Json<Value>> {
    require_admin(&s.pool, u, f).await?;
    if b.deadline <= Utc::now() { return Err(ApiError::bad("마감 시각은 지금보다 뒤여야 해요.")); }
    let mut tx = s.pool.begin().await?;
    let n = sqlx::query("update public.game_state set phase = 'final', final_deadline = $2, updated_at = now() where festival_id = $1 and phase in ('free','final')").bind(f).bind(b.deadline).execute(&mut *tx).await?.rows_affected();
    if n == 0 { return Err(ApiError::bad("지금은 최종 선택을 열 수 없어요.")); }
    event(&mut tx, f, None, "final", "신 앞의 맹세 시간입니다. 국가장은 최종 선택을 제출해 주세요.").await?;
    tx.commit().await?;
    Ok(Json(json!({ "phase": "final" })))
}

async fn resolve(State(s): State<AppState>, AuthUser(u): AuthUser, Path(f): Path<i64>) -> ApiResult<Json<Value>> {
    require_admin(&s.pool, u, f).await?;
    // Read before the transaction opens: a pool query while holding a transaction can deadlock a full pool.
    let g = gauge(&s.pool, f).await?;
    let mut tx = s.pool.begin().await?;
    // Lock the game row so two admins pressing resolve at once judge only once.
    let st = sqlx::query("select phase, ending is not null from public.game_state where festival_id = $1 for update").bind(f).fetch_optional(&mut *tx).await?.ok_or_else(|| ApiError::bad("게임이 준비되지 않았어요."))?;
    if st.get::<bool, _>(1) { return Err(ApiError::conflict("이미 엔딩이 판정됐어요.")); }
    if st.get::<String, _>(0) != "final" { return Err(ApiError::bad("최종 선택 단계에서만 판정할 수 있어요.")); }
    let rows = sqlx::query("select t.id, t.score, k.final_choice, coalesce(k.truth_unlocked,false), coalesce(k.autonomy_met,false) from public.teams t
                            left join public.kingdom_state k on k.team_id = t.id where t.festival_id = $1 and t.kingdom_key is not null order by t.id").bind(f).fetch_all(&mut *tx).await?;
    let ks: Vec<Kingdom> = rows.iter().map(|r| Kingdom { id: r.get(0), score: r.get(1), truth: r.get(3), autonomy: r.get(4),
        choice: r.get::<Option<String>, _>(2).and_then(|c| match c.as_str() { "rescue" => Some(Choice::Rescue), "solidarity" => Some(Choice::Solidarity), _ => None }) }).collect();
    if ks.len() < 2 { return Err(ApiError::bad("왕국이 배정되지 않았어요.")); }
    let verdict = ending::resolve(g, &ks);
    for (team, pts, why) in &verdict.bonuses { award(&mut tx, *team, *pts as i32, "ending", None, why, Some(u), None, Some(format!("{why} 보너스 +{pts}점"))).await?; }
    let label = |e: Ending| match e { Ending::A => "A", Ending::B => "B", Ending::C => "C", Ending::D => "D" };
    let result = json!({ "gauge": g, "endings": verdict.endings.iter().map(|(t, e)| json!({ "team_id": t, "ending": label(*e) })).collect::<Vec<_>>(),
                         "bonuses": verdict.bonuses.iter().map(|(t, p, w)| json!({ "team_id": t, "points": p, "reason": w })).collect::<Vec<_>>() });
    sqlx::query("update public.game_state set phase = 'ended', ending = $2, updated_at = now() where festival_id = $1").bind(f).bind(&result).execute(&mut *tx).await?;
    event(&mut tx, f, None, "ending", "엔딩이 결정되었어요!").await?;
    tx.commit().await?;
    Ok(Json(result))
}

#[derive(Deserialize)]
struct ForceBody { mission_id: i64, team_id: i64 }

/// Escape hatch when a mini-game breaks on the day: operators can mark a mission solved.
async fn force_complete(State(s): State<AppState>, AuthUser(u): AuthUser, Path(f): Path<i64>, Json(b): Json<ForceBody>) -> ApiResult<Json<Value>> {
    require_admin(&s.pool, u, f).await?;
    let mut tx = s.pool.begin().await?;
    let m = load_mission(&mut tx, b.mission_id).await?;
    let ok: bool = sqlx::query_scalar("select exists(select 1 from public.teams where id = $1 and festival_id = $2 and kingdom_key = $3)").bind(b.team_id).bind(f).bind(&m.key).fetch_one(&mut *tx).await?;
    if m.festival != f || !ok { return Err(ApiError::bad("미션과 팀이 맞지 않아요.")); }
    let done = complete(&mut tx, &m, b.team_id, Some(u)).await?;
    tx.commit().await?;
    Ok(Json(json!({ "completed": done })))
}

#[derive(Deserialize)]
struct QrBody { kind: String, mission_id: Option<i64>, slot: Option<i32>, label: String, meta: Option<Value> }

async fn qr_create(State(s): State<AppState>, AuthUser(u): AuthUser, Path(f): Path<i64>, Json(b): Json<QrBody>) -> ApiResult<Json<Value>> {
    require_admin(&s.pool, u, f).await?;
    if !matches!(b.kind.as_str(), "mission" | "decoy" | "dusk" | "altar") { return Err(ApiError::bad("QR 종류를 확인해 주세요.")); }
    if b.kind == "mission" && b.mission_id.is_none() { return Err(ApiError::bad("미션 QR에는 미션이 필요해요.")); }
    let token = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    let id: i64 = sqlx::query_scalar("insert into public.game_qr(festival_id, kind, mission_id, slot, label, meta, token) values ($1,$2,$3,$4,$5,$6,$7) returning id")
        .bind(f).bind(&b.kind).bind(b.mission_id).bind(b.slot.unwrap_or(0)).bind(b.label.trim()).bind(b.meta.unwrap_or_else(|| json!({}))).bind(&token).fetch_one(&s.pool).await?;
    Ok(Json(json!({ "id": id, "token": token })))
}

async fn qr_list(State(s): State<AppState>, AuthUser(u): AuthUser, Path(f): Path<i64>) -> ApiResult<Json<Value>> {
    require_admin(&s.pool, u, f).await?;
    let rows = sqlx::query("select id, kind, mission_id, slot, label, meta, token from public.game_qr where festival_id = $1 order by id").bind(f).fetch_all(&s.pool).await?;
    Ok(Json(json!(rows.iter().map(|r| json!({ "id": r.get::<i64, _>(0), "kind": r.get::<String, _>(1), "mission_id": r.get::<Option<i64>, _>(2), "slot": r.get::<i32, _>(3),
        "label": r.get::<String, _>(4), "meta": r.get::<Value, _>(5), "token": r.get::<String, _>(6) })).collect::<Vec<_>>())))
}

#[derive(Deserialize)]
struct EggBody { team_id: i64 }

/// 이스터에그: 붉은 실 팥찌 1개당 500점. 관리자 또는 부스 운영자가 접수한다.
async fn egg(State(s): State<AppState>, AuthUser(u): AuthUser, Path(f): Path<i64>, Json(b): Json<EggBody>) -> ApiResult<Json<Value>> {
    let operator: bool = sqlx::query_scalar("select exists(select 1 from public.festival_member_roles where festival_id = $1 and user_id = $2 and role in ('owner','admin','staff','booth_operator'))").bind(f).bind(u).fetch_one(&s.pool).await?;
    if !operator { return Err(ApiError::forbidden()); }
    let mut tx = s.pool.begin().await?;
    let ok: bool = sqlx::query_scalar("select exists(select 1 from public.teams where id = $1 and festival_id = $2 and kingdom_key is not null)").bind(b.team_id).bind(f).fetch_one(&mut *tx).await?;
    if !ok { return Err(ApiError::bad("왕국 팀이 아니에요.")); }
    award(&mut tx, b.team_id, 500, "easter_egg", None, "붉은 실 팥찌", Some(u), None, Some("붉은 실 팥찌가 도착했어요! +500점".into())).await?;
    tx.commit().await?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
struct SpotBody { booth_id: i64, team_id: i64 }

/// 신의 주목: 부스 운영자가 놀라운 성과를 낸 왕국에 +50점. 부스당 1시간에 최대 3회.
async fn spotlight(State(s): State<AppState>, AuthUser(u): AuthUser, Json(b): Json<SpotBody>) -> ApiResult<Json<Value>> {
    let booth = sqlx::query("select festival_id, name from public.booths where id = $1").bind(b.booth_id).fetch_optional(&s.pool).await?.ok_or_else(|| ApiError::bad("없는 부스예요."))?;
    let (f, name): (i64, String) = (booth.get(0), booth.get(1));
    let allowed = is_admin(&s.pool, u, f).await?
        || sqlx::query_scalar::<_, bool>("select exists(select 1 from public.booth_members where booth_id = $1 and user_id = $2)").bind(b.booth_id).bind(u).fetch_one(&s.pool).await?;
    if !allowed { return Err(ApiError::forbidden()); }
    let mut tx = s.pool.begin().await?;
    // Serialise per booth so the hourly cap cannot be beaten by double taps.
    sqlx::query("select id from public.booths where id = $1 for update").bind(b.booth_id).execute(&mut *tx).await?;
    let used: i64 = sqlx::query_scalar("select count(*) from public.score_events where source = 'spotlight' and source_id = $1 and created_at > now() - interval '1 hour'").bind(b.booth_id).fetch_one(&mut *tx).await?;
    if used >= 3 { return Err(ApiError::conflict("이 부스는 1시간에 최대 3번까지만 신의 주목을 줄 수 있어요.")); }
    let ok: bool = sqlx::query_scalar("select exists(select 1 from public.teams where id = $1 and festival_id = $2 and kingdom_key is not null)").bind(b.team_id).bind(f).fetch_one(&mut *tx).await?;
    if !ok { return Err(ApiError::bad("왕국 팀이 아니에요.")); }
    award(&mut tx, b.team_id, 50, "spotlight", Some(b.booth_id), "신의 주목", Some(u), None, Some(format!("신의 주목! {name}에서 놀라운 성과를 냈어요. +50점"))).await?;
    tx.commit().await?;
    Ok(Json(json!({ "remaining": 2 - used })))
}

/// Operators edit mission copy, hints, answers, quiz questions and images without a deploy.
async fn mission_get(State(s): State<AppState>, AuthUser(u): AuthUser, Path((f, id)): Path<(i64, i64)>) -> ApiResult<Json<Value>> {
    require_admin(&s.pool, u, f).await?;
    let r = sqlx::query("select title, location, hint, intro_text, outro_text, public_config, secret_config from public.missions where id = $1 and festival_id = $2").bind(id).bind(f).fetch_optional(&s.pool).await?
        .ok_or_else(|| ApiError::bad("없는 미션이에요."))?;
    Ok(Json(json!({ "title": r.get::<String, _>(0), "location": r.get::<Option<String>, _>(1), "hint": r.get::<Option<String>, _>(2), "intro_text": r.get::<Option<String>, _>(3),
        "outro_text": r.get::<Option<String>, _>(4), "public_config": r.get::<Value, _>(5), "secret_config": r.get::<Value, _>(6) })))
}

#[derive(Deserialize)]
struct MissionEdit { title: String, location: Option<String>, hint: Option<String>, intro_text: Option<String>, outro_text: Option<String>, public_config: Value, secret_config: Value }

async fn mission_put(State(s): State<AppState>, AuthUser(u): AuthUser, Path((f, id)): Path<(i64, i64)>, Json(b): Json<MissionEdit>) -> ApiResult<Json<Value>> {
    require_admin(&s.pool, u, f).await?;
    if !b.public_config.is_object() || !b.secret_config.is_object() { return Err(ApiError::bad("설정은 JSON 객체여야 해요.")); }
    let n = sqlx::query("update public.missions set title = $3, location = $4, hint = $5, intro_text = $6, outro_text = $7, public_config = $8, secret_config = $9 where id = $1 and festival_id = $2")
        .bind(id).bind(f).bind(&b.title).bind(&b.location).bind(&b.hint).bind(&b.intro_text).bind(&b.outro_text).bind(&b.public_config).bind(&b.secret_config).execute(&s.pool).await?.rows_affected();
    if n == 0 { return Err(ApiError::bad("없는 미션이에요.")); }
    Ok(Json(json!({ "ok": true })))
}

async fn papers_get(State(s): State<AppState>, AuthUser(u): AuthUser, Path(f): Path<i64>) -> ApiResult<Json<Value>> {
    require_admin(&s.pool, u, f).await?;
    let rows = sqlx::query("select number, foreign_text, language, answer_ko from public.dusk_papers where festival_id = $1 order by number").bind(f).fetch_all(&s.pool).await?;
    Ok(Json(json!(rows.iter().map(|r| json!({ "number": r.get::<i32, _>(0), "foreign_text": r.get::<String, _>(1), "language": r.get::<String, _>(2), "answer_ko": r.get::<String, _>(3) })).collect::<Vec<_>>())))
}

#[derive(Deserialize)]
struct PaperEdit { foreign_text: String, language: String, answer_ko: String }

async fn paper_put(State(s): State<AppState>, AuthUser(u): AuthUser, Path((f, n)): Path<(i64, i32)>, Json(b): Json<PaperEdit>) -> ApiResult<Json<Value>> {
    require_admin(&s.pool, u, f).await?;
    if b.foreign_text.trim().is_empty() || b.answer_ko.trim().is_empty() { return Err(ApiError::bad("문구와 정답을 모두 입력해 주세요.")); }
    sqlx::query("update public.dusk_papers set foreign_text = $3, language = $4, answer_ko = $5 where festival_id = $1 and number = $2")
        .bind(f).bind(n).bind(b.foreign_text.trim()).bind(b.language.trim()).bind(b.answer_ko.trim()).execute(&s.pool).await?;
    Ok(Json(json!({ "ok": true })))
}
