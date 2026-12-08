//! Participant-facing game API. Every rule check happens here or in game::service, never in the client.
use crate::{AppState, auth::AuthUser, error::{ApiError, ApiResult}, game::{equation, service::*}};
use axum::{Json, Router, extract::{Path, State}, routing::{get, post}};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::Row;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/game/home", get(home))
        .route("/game/scan", post(scan))
        .route("/game/missions/{id}/answer", post(answer))
        .route("/game/missions/{id}/quiz", get(quiz_questions).post(quiz_submit))
        .route("/game/missions/{id}/equation", post(equation_submit))
        .route("/game/dusk/join", post(dusk_join))
        .route("/game/dusk/answer", post(dusk_answer))
        .route("/game/final/choice", post(final_choice))
        .route("/game/record", post(record))
        .route("/game/vote", post(vote))
        .route("/game/volunteer", post(volunteer))
        .route("/game/sacrifice", post(sacrifice))
        .route("/game/board/{festival}", get(board))
}

async fn home(State(s): State<AppState>, AuthUser(user): AuthUser) -> ApiResult<Json<Value>> {
    let me = me_team(&s.pool, user).await?;
    let Some(state) = sqlx::query("select phase, final_deadline, easter_egg_active, dusk_done, ending from public.game_state where festival_id = $1").bind(me.festival).fetch_optional(&s.pool).await? else {
        return Ok(Json(json!({ "game": false })));
    };
    let phase: String = state.get(0);
    let key = me.key.clone().unwrap_or_default();
    let missions = sqlx::query(
        "select m.id, m.seq, m.title, m.kind, m.points, m.required_players, m.location, m.hint, m.intro_text, m.outro_text, m.public_config,
                coalesce(p.status = 'done', false), coalesce(p.attempts, 0),
                coalesce((select bool_or(pp.status = 'done') from public.mission_progress pp join public.missions pm on pm.id = pp.mission_id
                          where pm.festival_id = m.festival_id and pm.kingdom_key = m.kingdom_key and pm.seq = m.seq - 1 and pp.team_id = $2), m.seq = 1),
                coalesce((select array_agg(distinct c.slot) from public.mission_checkins c where c.mission_id = m.id and c.team_id = $2), '{}'),
                (select count(distinct c.user_id) from public.mission_checkins c where c.mission_id = m.id and c.team_id = $2)
         from public.missions m left join public.mission_progress p on p.mission_id = m.id and p.team_id = $2
         where m.festival_id = $1 and m.kingdom_key = $3 order by m.seq")
        .bind(me.festival).bind(me.team).bind(&key).fetch_all(&s.pool).await?;
    let missions: Vec<Value> = missions.iter().map(|r| {
        let (done, unlocked): (bool, bool) = (r.get(11), r.get(13));
        let (id, seq, title): (i64, i32, String) = (r.get(0), r.get(1), r.get(2));
        if !unlocked && !done { return json!({ "id": id, "seq": seq, "title": "???", "status": "locked" }); }
        json!({ "id": id, "seq": seq, "title": title, "kind": r.get::<String, _>(3), "points": r.get::<i32, _>(4), "required_players": r.get::<i32, _>(5),
                "location": r.get::<Option<String>, _>(6), "hint": r.get::<Option<String>, _>(7), "intro_text": r.get::<Option<String>, _>(8),
                "outro_text": if done { r.get::<Option<String>, _>(9) } else { None }, "public_config": r.get::<Value, _>(10),
                "status": if done { "done" } else { "active" }, "attempts": r.get::<i32, _>(12), "scanned_slots": r.get::<Vec<i32>, _>(14), "party": r.get::<i64, _>(15) })
    }).collect();
    let ks = sqlx::query("select truth_unlocked, autonomy_met, final_choice from public.kingdom_state where team_id = $1").bind(me.team).fetch_optional(&s.pool).await?;
    let teams = sqlx::query("select t.id, t.name, t.kingdom_key, t.score, t.primary_color, t.logo_url from public.teams t where t.festival_id = $1 and t.kingdom_key is not null order by t.score desc, t.id")
        .bind(me.festival).fetch_all(&s.pool).await?;
    let ranking: Vec<Value> = teams.iter().map(|t| json!({ "id": t.get::<i64, _>(0), "name": t.get::<String, _>(1), "key": t.get::<String, _>(2), "score": t.get::<i64, _>(3), "color": t.get::<String, _>(4), "logo_url": t.get::<Option<String>, _>(5) })).collect();
    let rank = ranking.iter().position(|t| t["id"] == me.team).map(|i| i + 1);
    let my_points: i64 = sqlx::query_scalar("select coalesce(sum(points), 0)::bigint from public.score_events where team_id = $1 and subject_user = $2").bind(me.team).bind(user).fetch_one(&s.pool).await?;
    let papers: Vec<Value> = sqlx::query("select number, answer_ko from public.dusk_papers where festival_id = $1 and claimed_by_team = $2 order by number").bind(me.festival).bind(me.team).fetch_all(&s.pool).await?
        .iter().map(|r| json!({ "number": r.get::<i32, _>(0), "word": r.get::<String, _>(1) })).collect();
    let dusk_joined: bool = sqlx::query_scalar("select exists(select 1 from public.dusk_entries where festival_id = $1 and user_id = $2)").bind(me.festival).bind(user).fetch_one(&s.pool).await?;
    let vanished: bool = sqlx::query_scalar("select exists(select 1 from public.vanished_users where festival_id = $1 and user_id = $2)").bind(me.festival).bind(user).fetch_one(&s.pool).await?;
    let votes = sqlx::query("select choice, count(*) from public.kingdom_votes where team_id = $1 group by choice").bind(me.team).fetch_all(&s.pool).await?;
    let tally: serde_json::Map<String, Value> = votes.iter().map(|r| (r.get::<String, _>(0), json!(r.get::<i64, _>(1)))).collect();
    let my_vote: Option<String> = sqlx::query_scalar("select choice from public.kingdom_votes where team_id = $1 and user_id = $2").bind(me.team).bind(user).fetch_optional(&s.pool).await?;
    let records: i64 = sqlx::query_scalar("select count(*) from public.kingdom_records where team_id = $1").bind(me.team).fetch_one(&s.pool).await?;
    let sacrifices: i64 = sqlx::query_scalar("select count(*) from public.vanished_users v join public.team_members tm on tm.user_id = v.user_id where tm.team_id = $1 and v.reason = 'sacrifice'").bind(me.team).fetch_one(&s.pool).await?;
    let ended = phase == "ended";
    Ok(Json(json!({
        "game": true, "festival_id": me.festival, "phase": phase, "final_deadline": state.get::<Option<chrono::DateTime<chrono::Utc>>, _>(1), "easter_egg_active": state.get::<bool, _>(2), "dusk_done": state.get::<bool, _>(3),
        "ending": if ended { state.get::<Option<Value>, _>(4) } else { None },
        "gauge": gauge(&s.pool, me.festival).await?,
        "team": { "id": me.team, "key": key, "captain": me.captain, "rank": rank },
        "ranking": ranking, "my_points": my_points, "missions": missions, "papers": papers, "dusk_joined": dusk_joined, "vanished": vanished,
        "truth_unlocked": ks.as_ref().is_some_and(|r| r.get::<bool, _>(0)), "autonomy_met": ks.as_ref().is_some_and(|r| r.get::<bool, _>(1)),
        "final_choice": ks.as_ref().and_then(|r| r.get::<Option<String>, _>(2)),
        "votes": tally, "my_vote": my_vote, "records": records, "sacrifices": sacrifices,
    })))
}

#[derive(Deserialize)]
struct ScanBody { token: String }

async fn scan(State(s): State<AppState>, AuthUser(user): AuthUser, Json(b): Json<ScanBody>) -> ApiResult<Json<Value>> {
    let me = me_team(&s.pool, user).await?;
    let mut tx = s.pool.begin().await?;
    let qr = sqlx::query("select kind, mission_id, slot, meta from public.game_qr where token = $1 and festival_id = $2").bind(b.token.trim()).bind(me.festival).fetch_optional(&mut *tx).await?
        .ok_or_else(|| ApiError::bad("알 수 없는 QR이에요."))?;
    let (kind, mission_id, slot, meta): (String, Option<i64>, i32, Value) = (qr.get(0), qr.get(1), qr.get(2), qr.get(3));
    let out = match kind.as_str() {
        "decoy" => json!({ "type": "decoy", "message": meta["message"].as_str().unwrap_or("그건 아니야~") }),
        "altar" => json!({ "type": "altar" }),
        "dusk" => {
            // Inside a transaction only its own connection is used; asking the pool for a second one can deadlock when the pool is full.
            let ph: Option<String> = sqlx::query_scalar("select phase from public.game_state where festival_id = $1").bind(me.festival).fetch_optional(&mut *tx).await?;
            if ph.as_deref() != Some("dusk") { return Err(ApiError::bad("지금은 황혼의 시간이 아니에요.")); }
            let joined: bool = sqlx::query_scalar("select exists(select 1 from public.dusk_entries where festival_id = $1 and user_id = $2)").bind(me.festival).bind(user).fetch_one(&mut *tx).await?;
            if !joined { return Err(ApiError::bad("황혼의 시간 참가자로 선발되지 않았어요.")); }
            let n = meta["number"].as_i64().unwrap_or(0) as i32;
            let p = sqlx::query("select foreign_text, language, claimed_by_team from public.dusk_papers where festival_id = $1 and number = $2").bind(me.festival).bind(n).fetch_optional(&mut *tx).await?
                .ok_or_else(|| ApiError::bad("없는 종이예요."))?;
            json!({ "type": "dusk", "number": n, "foreign_text": p.get::<String, _>(0), "language": p.get::<String, _>(1), "claimed": p.get::<Option<i64>, _>(2).is_some() })
        }
        _ => {
            let m = load_mission(&mut tx, mission_id.ok_or_else(|| ApiError::bad("잘못된 QR이에요."))?).await?;
            ensure_playable(&mut tx, &me, &m).await?;
            if is_done(&mut tx, m.id, me.team).await? { return Ok(Json(json!({ "type": "mission", "mission_id": m.id, "completed": true, "already": true }))); }
            if m.kind == "party_scan" {
                let other: bool = sqlx::query_scalar("select exists(select 1 from public.mission_checkins where mission_id = $1 and user_id = $2 and slot <> $3)").bind(m.id).bind(user).bind(slot).fetch_one(&mut *tx).await?;
                if other { return Err(ApiError::bad("이미 다른 QR을 스캔했어요. 한 사람당 하나씩만 인정돼요.")); }
            }
            sqlx::query("insert into public.mission_checkins(mission_id, team_id, user_id, slot) values ($1,$2,$3,$4) on conflict do nothing").bind(m.id).bind(me.team).bind(user).bind(slot).execute(&mut *tx).await?;
            let scanned = scanned_slots(&mut tx, m.id, me.team).await?;
            let needed: Vec<i64> = m.secret["slots"].as_array().map(|a| a.iter().filter_map(Value::as_i64).collect()).unwrap_or_default();
            let all = !needed.is_empty() && needed.iter().all(|n| scanned.contains(&(*n as i32)));
            let completed = matches!(m.kind.as_str(), "scan" | "party_scan") && all && complete(&mut tx, &m, me.team, Some(user)).await?;
            json!({ "type": "mission", "mission_id": m.id, "completed": completed, "scanned_slots": scanned, "party": party_size(&mut tx, m.id, me.team).await? })
        }
    };
    tx.commit().await?;
    Ok(Json(out))
}

/// The mission screen opens only after its QR was scanned by someone on the team.
async fn require_gate(tx: &mut Tx<'_>, m: &Mission, team: i64) -> ApiResult<()> {
    if scanned_slots(tx, m.id, team).await?.is_empty() { return Err(ApiError::bad("먼저 현장의 QR을 스캔해 주세요.")); }
    Ok(())
}

async fn open_mission(tx: &mut Tx<'_>, me: &Me, id: i64) -> ApiResult<Mission> {
    let m = load_mission(tx, id).await?;
    ensure_playable(tx, me, &m).await?;
    require_gate(tx, &m, me.team).await?;
    if is_done(tx, m.id, me.team).await? { return Err(ApiError::conflict("이미 해결한 미션이에요.")); }
    Ok(m)
}

#[derive(Deserialize)]
struct AnswerBody { answer: String }

async fn answer(State(s): State<AppState>, AuthUser(user): AuthUser, Path(id): Path<i64>, Json(b): Json<AnswerBody>) -> ApiResult<Json<Value>> {
    let me = me_team(&s.pool, user).await?;
    let mut tx = s.pool.begin().await?;
    let m = open_mission(&mut tx, &me, id).await?;
    if !matches!(m.kind.as_str(), "code" | "similarity") { return Err(ApiError::bad("이 미션은 정답 입력 방식이 아니에요.")); }
    let right = m.secret["answer"].as_str().is_some_and(|a| norm(a) == norm(&b.answer));
    let out = if right {
        complete(&mut tx, &m, me.team, Some(user)).await?;
        json!({ "correct": true })
    } else {
        let attempts: i32 = sqlx::query_scalar("insert into public.mission_progress(mission_id, team_id, attempts) values ($1,$2,1) on conflict (mission_id, team_id) do update set attempts = public.mission_progress.attempts + 1 returning attempts")
            .bind(m.id).bind(me.team).fetch_one(&mut *tx).await?;
        let hint = m.secret["hints"].as_object().and_then(|h| h.iter().filter_map(|(k, v)| Some((k.parse::<i32>().ok()?, v.as_str()?))).filter(|(k, _)| *k <= attempts).max_by_key(|(k, _)| *k).map(|(_, v)| v.to_string()));
        json!({ "correct": false, "attempts": attempts, "hint": hint })
    };
    tx.commit().await?;
    Ok(Json(out))
}

async fn quiz_questions(State(s): State<AppState>, AuthUser(user): AuthUser, Path(id): Path<i64>) -> ApiResult<Json<Value>> {
    let me = me_team(&s.pool, user).await?;
    let mut tx = s.pool.begin().await?;
    let m = open_mission(&mut tx, &me, id).await?;
    let q: Value = sqlx::query_scalar("select public_config -> 'questions' from public.missions where id = $1").bind(m.id).fetch_one(&mut *tx).await?;
    Ok(Json(json!({ "questions": q })))
}

#[derive(Deserialize)]
struct QuizBody { answers: Vec<i32> }

async fn quiz_submit(State(s): State<AppState>, AuthUser(user): AuthUser, Path(id): Path<i64>, Json(b): Json<QuizBody>) -> ApiResult<Json<Value>> {
    let me = me_team(&s.pool, user).await?;
    let mut tx = s.pool.begin().await?;
    let m = open_mission(&mut tx, &me, id).await?;
    if m.kind != "quiz" { return Err(ApiError::bad("퀴즈 미션이 아니에요.")); }
    let key: Vec<i64> = m.secret["answers"].as_array().map(|a| a.iter().filter_map(Value::as_i64).collect()).unwrap_or_default();
    if key.is_empty() { return Err(ApiError::bad("퀴즈가 아직 준비되지 않았어요.")); }
    let correct = b.answers.iter().zip(&key).filter(|(a, k)| **a as i64 == **k).count();
    let pass = m.secret["pass"].as_u64().unwrap_or(3) as usize;
    let passed = correct >= pass && complete(&mut tx, &m, me.team, Some(user)).await?;
    tx.commit().await?;
    Ok(Json(json!({ "correct": correct, "total": key.len(), "passed": passed })))
}

#[derive(Deserialize)]
struct EquationBody { tokens: Vec<equation::Tok> }

async fn equation_submit(State(s): State<AppState>, AuthUser(user): AuthUser, Path(id): Path<i64>, Json(b): Json<EquationBody>) -> ApiResult<Json<Value>> {
    let me = me_team(&s.pool, user).await?;
    let mut tx = s.pool.begin().await?;
    let m = open_mission(&mut tx, &me, id).await?;
    if m.kind != "equation" { return Err(ApiError::bad("수식 미션이 아니에요.")); }
    if party_size(&mut tx, m.id, me.team).await? < m.players as i64 { return Err(ApiError::bad(format!("동행 {}명이 모두 QR을 스캔해야 해요.", m.players))); }
    let ok = equation::check(&b.tokens).map_err(|e| match e { equation::EqError::Cards(msg) => ApiError::bad(msg), equation::EqError::DivZero => ApiError::bad("0으로 나눌 수 없어요."), _ => ApiError::bad("식을 계산할 수 없어요.") })?;
    let out = if ok { complete(&mut tx, &m, me.team, Some(user)).await?; json!({ "correct": true }) } else { json!({ "correct": false }) };
    tx.commit().await?;
    Ok(Json(out))
}

async fn dusk_join(State(s): State<AppState>, AuthUser(user): AuthUser) -> ApiResult<Json<Value>> {
    let me = me_team(&s.pool, user).await?;
    if me.key.is_none() || phase(&s.pool, me.festival).await? != "dusk" { return Err(ApiError::bad("지금은 황혼의 시간이 아니에요.")); }
    let mut tx = s.pool.begin().await?;
    // Lock the team row so two phones cannot both take the last seat.
    sqlx::query("select id from public.teams where id = $1 for update").bind(me.team).execute(&mut *tx).await?;
    let joined: bool = sqlx::query_scalar("select exists(select 1 from public.dusk_entries where festival_id = $1 and user_id = $2)").bind(me.festival).bind(user).fetch_one(&mut *tx).await?;
    if !joined {
        let n: i64 = sqlx::query_scalar("select count(*) from public.dusk_entries where team_id = $1").bind(me.team).fetch_one(&mut *tx).await?;
        if n >= 5 { return Err(ApiError::conflict("우리 왕국의 참가 정원 5명이 이미 찼어요.")); }
        sqlx::query("insert into public.dusk_entries(festival_id, team_id, user_id) values ($1,$2,$3)").bind(me.festival).bind(me.team).bind(user).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok(Json(json!({ "joined": true })))
}

#[derive(Deserialize)]
struct DuskAnswer { token: String, answer: String }

async fn dusk_answer(State(s): State<AppState>, AuthUser(user): AuthUser, Json(b): Json<DuskAnswer>) -> ApiResult<Json<Value>> {
    let me = me_team(&s.pool, user).await?;
    if phase(&s.pool, me.festival).await? != "dusk" { return Err(ApiError::bad("지금은 황혼의 시간이 아니에요.")); }
    let mut tx = s.pool.begin().await?;
    let joined: bool = sqlx::query_scalar("select exists(select 1 from public.dusk_entries where festival_id = $1 and user_id = $2)").bind(me.festival).bind(user).fetch_one(&mut *tx).await?;
    if !joined { return Err(ApiError::forbidden()); }
    let number: i32 = sqlx::query_scalar("select (meta->>'number')::int from public.game_qr where token = $1 and festival_id = $2 and kind = 'dusk'").bind(b.token.trim()).bind(me.festival).fetch_optional(&mut *tx).await?
        .flatten().ok_or_else(|| ApiError::bad("황혼의 종이 QR이 아니에요."))?;
    let p = sqlx::query("select answer_ko from public.dusk_papers where festival_id = $1 and number = $2 for update").bind(me.festival).bind(number).fetch_one(&mut *tx).await?;
    if norm(&p.get::<String, _>(0)) != norm(&b.answer) { return Ok(Json(json!({ "correct": false }))); }
    let won = sqlx::query("update public.dusk_papers set claimed_by_team = $3, claimed_at = now() where festival_id = $1 and number = $2 and claimed_by_team is null").bind(me.festival).bind(number).bind(me.team).execute(&mut *tx).await?.rows_affected();
    if won == 0 { return Err(ApiError::conflict("이미 다른 왕국이 가져간 종이예요.")); }
    event(&mut tx, me.festival, Some(me.team), "dusk", &format!("{} 왕국이 황혼의 종이 {}번을 찾았어요!", me.key.as_deref().unwrap_or(""), number)).await?;
    tx.commit().await?;
    Ok(Json(json!({ "correct": true, "number": number })))
}

#[derive(Deserialize)]
struct ChoiceBody { choice: String }

async fn final_choice(State(s): State<AppState>, AuthUser(user): AuthUser, Json(b): Json<ChoiceBody>) -> ApiResult<Json<Value>> {
    let me = me_team(&s.pool, user).await?;
    if !me.captain { return Err(ApiError::bad("최종 선택은 국가장만 제출할 수 있어요.")); }
    if !matches!(b.choice.as_str(), "rescue" | "solidarity") { return Err(ApiError::bad("선택을 확인해 주세요.")); }
    let r = sqlx::query("select phase, final_deadline < now() from public.game_state where festival_id = $1").bind(me.festival).fetch_optional(&s.pool).await?.ok_or_else(|| ApiError::bad("게임이 시작되지 않았어요."))?;
    if r.get::<String, _>(0) != "final" || r.get::<Option<bool>, _>(1).unwrap_or(false) { return Err(ApiError::bad("지금은 최종 선택을 받지 않아요.")); }
    let mut tx = s.pool.begin().await?;
    ensure_kingdom_state(&mut tx, me.team).await?;
    sqlx::query("update public.kingdom_state set final_choice = $2, final_submitted_at = now() where team_id = $1").bind(me.team).bind(&b.choice).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(Json(json!({ "submitted": true })))
}

/// Only a kingdom that solved its 5th mission may satisfy its 자립 조건.
async fn require_truth(s: &AppState, me: &Me, key: &str) -> ApiResult<()> {
    if me.key.as_deref() != Some(key) { return Err(ApiError::forbidden()); }
    let ok: bool = sqlx::query_scalar("select coalesce((select truth_unlocked from public.kingdom_state where team_id = $1), false)").bind(me.team).fetch_one(&s.pool).await?;
    if ok { Ok(()) } else { Err(ApiError::bad("테마 미션 5를 먼저 해결해야 해요.")) }
}

#[derive(Deserialize)]
struct RecordBody { body: String }

/// 행성 A 자립 조건: 천년 후의 사람들에게 남기는 한 줄 기록 10개 이상.
async fn record(State(s): State<AppState>, AuthUser(user): AuthUser, Json(b): Json<RecordBody>) -> ApiResult<Json<Value>> {
    let me = me_team(&s.pool, user).await?;
    require_truth(&s, &me, "A").await?;
    let text = b.body.trim();
    if text.is_empty() || text.chars().count() > 200 { return Err(ApiError::bad("기록은 1~200자로 남겨 주세요.")); }
    let mut tx = s.pool.begin().await?;
    sqlx::query("insert into public.kingdom_records(team_id, user_id, body) values ($1,$2,$3)").bind(me.team).bind(user).bind(text).execute(&mut *tx).await?;
    let n: i64 = sqlx::query_scalar("select count(*) from public.kingdom_records where team_id = $1").bind(me.team).fetch_one(&mut *tx).await?;
    if n >= 10 { ensure_kingdom_state(&mut tx, me.team).await?; sqlx::query("update public.kingdom_state set autonomy_met = true where team_id = $1").bind(me.team).execute(&mut *tx).await?; }
    tx.commit().await?;
    Ok(Json(json!({ "count": n, "autonomy_met": n >= 10 })))
}

/// 행성 C 최종 선택: 왕국원 과반수로 '내가 요석'(self) 또는 '소타가 요석'(sota)을 정한다.
async fn vote(State(s): State<AppState>, AuthUser(user): AuthUser, Json(b): Json<ChoiceBody>) -> ApiResult<Json<Value>> {
    let me = me_team(&s.pool, user).await?;
    require_truth(&s, &me, "C").await?;
    if !matches!(b.choice.as_str(), "self" | "sota") { return Err(ApiError::bad("선택을 확인해 주세요.")); }
    let mut tx = s.pool.begin().await?;
    sqlx::query("insert into public.kingdom_votes(team_id, user_id, choice) values ($1,$2,$3) on conflict (team_id, user_id) do update set choice = excluded.choice").bind(me.team).bind(user).bind(&b.choice).execute(&mut *tx).await?;
    let size: i64 = sqlx::query_scalar("select count(*) from public.team_members where team_id = $1").bind(me.team).fetch_one(&mut *tx).await?;
    let top = sqlx::query("select choice, count(*) from public.kingdom_votes where team_id = $1 group by choice order by 2 desc limit 1").bind(me.team).fetch_one(&mut *tx).await?;
    let (winner, n): (String, i64) = (top.get(0), top.get(1));
    let decided = n * 2 > size;
    // 'sota' is decided right away; 'self' still needs a volunteer before the condition is met.
    if decided && winner == "sota" { ensure_kingdom_state(&mut tx, me.team).await?; sqlx::query("update public.kingdom_state set autonomy_met = true where team_id = $1").bind(me.team).execute(&mut *tx).await?; }
    tx.commit().await?;
    Ok(Json(json!({ "decided": decided.then_some(winner) })))
}

async fn volunteer(State(s): State<AppState>, AuthUser(user): AuthUser) -> ApiResult<Json<Value>> {
    let me = me_team(&s.pool, user).await?;
    require_truth(&s, &me, "C").await?;
    let mut tx = s.pool.begin().await?;
    sqlx::query("select id from public.teams where id = $1 for update").bind(me.team).execute(&mut *tx).await?;
    let size: i64 = sqlx::query_scalar("select count(*) from public.team_members where team_id = $1").bind(me.team).fetch_one(&mut *tx).await?;
    let selfs: i64 = sqlx::query_scalar("select count(*) from public.kingdom_votes where team_id = $1 and choice = 'self'").bind(me.team).fetch_one(&mut *tx).await?;
    if selfs * 2 <= size { return Err(ApiError::bad("'내가 요석'이 과반수로 정해지지 않았어요.")); }
    let taken: bool = sqlx::query_scalar("select exists(select 1 from public.vanished_users v join public.team_members tm on tm.user_id = v.user_id where tm.team_id = $1 and v.reason = 'yoseok')").bind(me.team).fetch_one(&mut *tx).await?;
    if taken { return Err(ApiError::conflict("이미 요석이 된 왕국원이 있어요.")); }
    sqlx::query("insert into public.vanished_users(festival_id, user_id, reason) values ($1,$2,'yoseok') on conflict do nothing").bind(me.festival).bind(user).execute(&mut *tx).await?;
    award(&mut tx, me.team, 300, "sacrifice", None, "요석 지원", Some(user), Some(user), Some("한 왕국원이 스스로 요석이 되었어요.".into())).await?;
    ensure_kingdom_state(&mut tx, me.team).await?;
    sqlx::query("update public.kingdom_state set autonomy_met = true where team_id = $1").bind(me.team).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(Json(json!({ "volunteered": true })))
}

#[derive(Deserialize)]
struct AltarBody { token: String }

/// 행성 B: 팥찌를 제단에 바친다. 3명 이상이면 자립 조건, 5명 이상이면 +300점. 바친 사람은 이후 부스 점수가 쌓이지 않는다.
async fn sacrifice(State(s): State<AppState>, AuthUser(user): AuthUser, Json(b): Json<AltarBody>) -> ApiResult<Json<Value>> {
    let me = me_team(&s.pool, user).await?;
    require_truth(&s, &me, "B").await?;
    let mut tx = s.pool.begin().await?;
    let altar: bool = sqlx::query_scalar("select exists(select 1 from public.game_qr where token = $1 and festival_id = $2 and kind = 'altar')").bind(b.token.trim()).bind(me.festival).fetch_one(&mut *tx).await?;
    if !altar { return Err(ApiError::bad("제단 QR이 아니에요.")); }
    let added = sqlx::query("insert into public.vanished_users(festival_id, user_id, reason) values ($1,$2,'sacrifice') on conflict do nothing").bind(me.festival).bind(user).execute(&mut *tx).await?.rows_affected();
    if added == 0 { return Err(ApiError::conflict("이미 팥찌를 바쳤어요.")); }
    let n: i64 = sqlx::query_scalar("select count(*) from public.vanished_users v join public.team_members tm on tm.user_id = v.user_id where tm.team_id = $1 and v.reason = 'sacrifice'").bind(me.team).fetch_one(&mut *tx).await?;
    event(&mut tx, me.festival, Some(me.team), "sacrifice", &format!("{} 왕국에서 팥찌를 바친 사람이 {}명이 되었어요.", me.key.as_deref().unwrap_or(""), n)).await?;
    if n >= 3 { ensure_kingdom_state(&mut tx, me.team).await?; sqlx::query("update public.kingdom_state set autonomy_met = true where team_id = $1").bind(me.team).execute(&mut *tx).await?; }
    if n == 5 { award(&mut tx, me.team, 300, "sacrifice", None, "팥찌 5명 이상", None, None, None).await?; }
    tx.commit().await?;
    Ok(Json(json!({ "count": n, "autonomy_met": n >= 3 })))
}

/// Public scoreboard for the 3rd-floor display; no login so the TV can stay signed out.
async fn board(State(s): State<AppState>, Path(festival): Path<i64>) -> ApiResult<Json<Value>> {
    if let Some((at, v)) = s.board_cache.lock().unwrap_or_else(|e| e.into_inner()).get(&festival) {
        if at.elapsed() < std::time::Duration::from_secs(1) { return Ok(Json(v.clone())); }
    }
    let v = board_query(&s, festival).await?;
    s.board_cache.lock().unwrap_or_else(|e| e.into_inner()).insert(festival, (std::time::Instant::now(), v.clone()));
    Ok(Json(v))
}

async fn board_query(s: &AppState, festival: i64) -> ApiResult<Value> {
    let Some(st) = sqlx::query("select phase, final_deadline, easter_egg_active, ending from public.game_state where festival_id = $1").bind(festival).fetch_optional(&s.pool).await? else { return Ok(json!({ "game": false })); };
    let teams = sqlx::query("select id, name, kingdom_key, score, primary_color, logo_url from public.teams where festival_id = $1 and kingdom_key is not null order by score desc, id").bind(festival).fetch_all(&s.pool).await?;
    let events = sqlx::query("select id, team_id, kind, body, created_at from public.game_events where festival_id = $1 order by id desc limit 20").bind(festival).fetch_all(&s.pool).await?;
    let phase: String = st.get(0);
    Ok(json!({
        "game": true, "phase": phase, "final_deadline": st.get::<Option<chrono::DateTime<chrono::Utc>>, _>(1), "easter_egg_active": st.get::<bool, _>(2),
        "ending": if phase == "ended" { st.get::<Option<Value>, _>(3) } else { None },
        "gauge": gauge(&s.pool, festival).await?,
        "teams": teams.iter().map(|t| json!({ "id": t.get::<i64, _>(0), "name": t.get::<String, _>(1), "key": t.get::<String, _>(2), "score": t.get::<i64, _>(3), "color": t.get::<String, _>(4), "logo_url": t.get::<Option<String>, _>(5) })).collect::<Vec<_>>(),
        "events": events.iter().map(|e| json!({ "id": e.get::<i64, _>(0), "team_id": e.get::<Option<i64>, _>(1), "kind": e.get::<String, _>(2), "body": e.get::<String, _>(3), "at": e.get::<chrono::DateTime<chrono::Utc>, _>(4) })).collect::<Vec<_>>(),
    }))
}
