//! Live co-op mini-games. State is per mission per team in `mission_sessions`; every move is validated here.
use crate::{AppState, auth::AuthUser, error::{ApiError, ApiResult}, game::{minigames::*, service::*}};
use axum::{Json, Router, extract::{Path, State}, routing::get};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

pub fn router() -> Router<AppState> {
    Router::new().route("/game/missions/{id}/play", get(view).post(act))
}

fn now_ms() -> i64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0) }

struct Ctx { me: Me, m: Mission, party: i64, slot: i64, done: bool }

/// Loads the mission for this player. Team-wide state is locked with `for update` when `lock` is set.
async fn ctx(tx: &mut Tx<'_>, me: Me, user: Uuid, id: i64) -> ApiResult<Ctx> {
    let m = load_mission(tx, id).await?;
    ensure_playable(tx, &me, &m).await?;
    let done = is_done(tx, m.id, me.team).await?;
    let party = party_size(tx, m.id, me.team).await?;
    // Play order = order the team scanned in, so a player's column in the pipe puzzle stays fixed.
    let order: Vec<Uuid> = sqlx::query_scalar("select user_id from public.mission_checkins where mission_id = $1 and team_id = $2 group by user_id order by min(created_at), user_id").bind(m.id).bind(me.team).fetch_all(&mut **tx).await?;
    let slot = order.iter().position(|u| *u == user).map(|i| i as i64).unwrap_or(-1);
    Ok(Ctx { me, m, party, slot, done })
}

async fn state(tx: &mut Tx<'_>, c: &Ctx) -> ApiResult<Value> {
    sqlx::query("insert into public.mission_sessions(mission_id, team_id) values ($1,$2) on conflict do nothing").bind(c.m.id).bind(c.me.team).execute(&mut **tx).await?;
    Ok(sqlx::query_scalar("select state from public.mission_sessions where mission_id = $1 and team_id = $2 for update").bind(c.m.id).bind(c.me.team).fetch_one(&mut **tx).await?)
}

async fn save(tx: &mut Tx<'_>, c: &Ctx, st: &Value) -> ApiResult<()> {
    sqlx::query("update public.mission_sessions set state = $3, updated_at = now() where mission_id = $1 and team_id = $2").bind(c.m.id).bind(c.me.team).bind(st).execute(&mut **tx).await?;
    Ok(())
}

fn need_party(c: &Ctx) -> ApiResult<()> {
    if c.party < c.m.players as i64 { return Err(ApiError::bad(format!("함께할 친구가 더 필요해요. ({}/{}명 QR 스캔)", c.party, c.m.players))); }
    if c.slot < 0 { return Err(ApiError::bad("먼저 QR을 스캔해 파티에 참여해 주세요.")); }
    Ok(())
}

fn base(c: &Ctx) -> Value { json!({ "kind": c.m.kind, "done": c.done, "party": c.party, "need": c.m.players, "slot": c.slot }) }

fn relay_fresh(seed: i64) -> Value {
    json!({ "word": RELAY_STARTS[(seed.unsigned_abs() as usize) % RELAY_STARTS.len()], "used": [], "streak": 0, "mistakes": 0, "deadline": now_ms() + RELAY_SECONDS * 1000, "last": null })
}

async fn view(State(s): State<AppState>, AuthUser(user): AuthUser, Path(id): Path<i64>) -> ApiResult<Json<Value>> {
    let me = me_team(&s.pool, user).await?;
    let mut tx = s.pool.begin().await?;
    let c = ctx(&mut tx, me, user, id).await?;
    let mut out = base(&c);
    if c.done || (c.m.players > 1 && c.party < c.m.players as i64) { tx.commit().await?; return Ok(Json(out)); }
    let mut st = state(&mut tx, &c).await?;
    match c.m.kind.as_str() {
        "relay" => {
            if st.get("word").is_none() { st = relay_fresh(now_ms() ^ c.m.id); save(&mut tx, &c, &st).await?; }
            out["word"] = st["word"].clone(); out["streak"] = st["streak"].clone(); out["mistakes"] = st["mistakes"].clone();
            out["goal"] = json!(RELAY_GOAL); out["max_mistakes"] = json!(RELAY_MISTAKES);
            out["ms_left"] = json!((st["deadline"].as_i64().unwrap_or(0) - now_ms()).max(0));
            out["my_turn"] = json!(st["last"].as_str() != Some(&user.to_string()));
        }
        "timing" => {
            if st.get("stage").is_none() { st = json!({ "stage": 0, "t0": now_ms() }); save(&mut tx, &c, &st).await?; }
            let stage = st["stage"].as_u64().unwrap_or(0) as usize;
            let (period, lo, hi) = TIMING[stage.min(2)];
            out.as_object_mut().unwrap().extend([("stage".into(), json!(stage)), ("stages".into(), json!(3)), ("period".into(), json!(period)), ("lo".into(), json!(lo)), ("hi".into(), json!(hi)),
                ("elapsed".into(), json!(now_ms() - st["t0"].as_i64().unwrap_or(0))), ("server_now".into(), json!(now_ms()))]);
        }
        "tablet" => { out["pieces"] = json!(tablet_pieces()); }
        "pipe" => {
            if st.get("tiles").is_none() {
                let (g, start, _) = pipes_generate(now_ms() as u64 ^ (c.m.id as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
                st = json!({ "tiles": pipes_to_json(&g), "start": start }); save(&mut tx, &c, &st).await?;
            }
            out["tiles"] = st["tiles"].clone(); out["start"] = st["start"].clone(); out["my_col"] = json!(c.slot);
        }
        _ => return Err(ApiError::bad("이 미션에는 실시간 화면이 없어요.")),
    }
    tx.commit().await?;
    Ok(Json(out))
}

#[derive(Deserialize)]
struct Act { action: String, word: Option<String>, at: Option<i64>, placement: Option<Vec<usize>>, row: Option<usize>, col: Option<usize> }

async fn act(State(s): State<AppState>, AuthUser(user): AuthUser, Path(id): Path<i64>, Json(b): Json<Act>) -> ApiResult<Json<Value>> {
    let me = me_team(&s.pool, user).await?;
    let mut tx = s.pool.begin().await?;
    let c = ctx(&mut tx, me, user, id).await?;
    if c.done { return Err(ApiError::conflict("이미 해결한 미션이에요.")); }
    need_party(&c)?;
    let mut st = state(&mut tx, &c).await?;
    let mut out = json!({ "ok": true });
    let mut solved = false;
    match (c.m.kind.as_str(), b.action.as_str()) {
        ("relay", "say") => {
            if st.get("word").is_none() { st = relay_fresh(now_ms() ^ c.m.id); }
            let word = b.word.unwrap_or_default().trim().to_string();
            let prev = st["word"].as_str().unwrap_or("").to_string();
            let used: Vec<String> = st["used"].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default();
            let me_id = user.to_string();
            let verdict = if now_ms() > st["deadline"].as_i64().unwrap_or(0) { Err("시간이 지났어요.") }
                else if st["last"].as_str() == Some(me_id.as_str()) { return Err(ApiError::bad("다른 친구가 이어 줄 차례예요.")); }
                else { relay_check(&prev, &word, &used) };
            match verdict {
                Ok(()) => {
                    let streak = st["streak"].as_i64().unwrap_or(0) + 1;
                    let mut u = used; u.push(prev); 
                    st = json!({ "word": word, "used": u, "streak": streak, "mistakes": st["mistakes"], "deadline": now_ms() + RELAY_SECONDS * 1000, "last": me_id });
                    if streak >= RELAY_GOAL { solved = true; }
                    out = json!({ "ok": true, "streak": streak });
                }
                Err(why) => {
                    let mistakes = st["mistakes"].as_i64().unwrap_or(0) + 1;
                    if mistakes >= RELAY_MISTAKES { st = relay_fresh(now_ms() ^ mistakes); out = json!({ "ok": false, "reason": why, "reset": true }); }
                    else { st["mistakes"] = json!(mistakes); st["deadline"] = json!(now_ms() + RELAY_SECONDS * 1000); out = json!({ "ok": false, "reason": why, "mistakes": mistakes }); }
                }
            }
        }
        ("timing", "press") => {
            if st.get("stage").is_none() { st = json!({ "stage": 0, "t0": now_ms() }); }
            let stage = st["stage"].as_u64().unwrap_or(0) as usize;
            // Trust the client's clock reading only within 400ms of the server's, so network lag does not decide the result.
            let now = now_ms();
            let at = b.at.filter(|a| (a - now).abs() <= 400).unwrap_or(now);
            let hit = timing_hit(stage.min(2), at - st["t0"].as_i64().unwrap_or(0));
            if hit {
                if stage >= 2 { solved = true; } else { st = json!({ "stage": stage + 1, "t0": now_ms() }); }
            } else { st["t0"] = json!(now_ms()); }
            out = json!({ "ok": hit, "stage": if hit { stage + 1 } else { stage } });
        }
        ("tablet", "submit") => {
            let ok = tablet_ok(&b.placement.unwrap_or_default(), &tablet_pieces());
            if ok { solved = true; }
            out = json!({ "ok": ok });
        }
        ("pipe", "rotate") => {
            let (row, col) = (b.row.unwrap_or(99), b.col.unwrap_or(99));
            if row >= N || col >= N { return Err(ApiError::bad("잘못된 칸이에요.")); }
            if col as i64 != c.slot { return Err(ApiError::bad("내 열(내 담당)만 돌릴 수 있어요.")); }
            let mut g = pipes_from_json(&st["tiles"]).ok_or_else(|| ApiError::bad("퍼즐을 먼저 열어 주세요."))?;
            g[row][col].rot = (g[row][col].rot + 1) % 4;
            let start = st["start"].as_u64().unwrap_or(0) as usize;
            st["tiles"] = pipes_to_json(&g);
            if pipes_solved(&g, start) { solved = true; }
        }
        ("similarity", "guess") => {
            let guess = b.word.unwrap_or_default().trim().to_string();
            if guess.is_empty() || guess.chars().count() > 12 { return Err(ApiError::bad("단어를 입력해 주세요.")); }
            let answer = c.m.secret["answer"].as_str().unwrap_or("").to_string();
            let (score, known) = similarity(&answer, &guess);
            if score == 100 { solved = true; }
            out = json!({ "ok": true, "word": guess, "score": score, "known": known });
        }
        _ => return Err(ApiError::bad("지원하지 않는 동작이에요.")),
    }
    save(&mut tx, &c, &st).await?;
    if solved { complete(&mut tx, &c.m, c.me.team, Some(user)).await?; out["solved"] = json!(true); }
    tx.commit().await?;
    Ok(Json(out))
}
