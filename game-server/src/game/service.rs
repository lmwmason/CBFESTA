//! Game rules that touch the database. Handlers stay thin; scoring lives here so every path scores the same way.
use crate::error::{ApiError, ApiResult};
use sqlx::{PgPool, Postgres, Row, Transaction};
use uuid::Uuid;

pub type Tx<'a> = Transaction<'a, Postgres>;

pub struct Me { pub team: i64, pub festival: i64, pub key: Option<String>, pub captain: bool }

pub async fn me_team(pool: &PgPool, user: Uuid) -> ApiResult<Me> {
    let r = sqlx::query("select t.id, t.festival_id, t.kingdom_key, tm.role from public.teams t join public.team_members tm on tm.team_id = t.id
                         where tm.user_id = $1 order by t.festival_id desc limit 1").bind(user).fetch_optional(pool).await?
        .ok_or_else(|| ApiError::bad("아직 왕국에 배정되지 않았어요."))?;
    Ok(Me { team: r.get(0), festival: r.get(1), key: r.get(2), captain: r.get::<String, _>(3) == "captain" })
}

pub async fn is_admin(pool: &PgPool, user: Uuid, festival: i64) -> ApiResult<bool> {
    Ok(sqlx::query_scalar("select exists(select 1 from public.festival_member_roles where festival_id = $1 and user_id = $2 and role in ('owner','admin'))")
        .bind(festival).bind(user).fetch_one(pool).await?)
}

pub async fn require_admin(pool: &PgPool, user: Uuid, festival: i64) -> ApiResult<()> {
    if is_admin(pool, user, festival).await? { Ok(()) } else { Err(ApiError::forbidden()) }
}

pub fn norm(s: &str) -> String { s.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_lowercase() }

/// Gauge rises with time and falls with each booth participation (기획서 V-2).
pub fn gauge_value(offset: f64, per_hour: f64, per_visit: f64, hours: f64, visits: i64) -> f64 {
    (offset + per_hour * hours.max(0.0) - per_visit * visits as f64).clamp(0.0, 100.0)
}

pub async fn gauge(pool: &PgPool, festival: i64) -> ApiResult<f64> {
    let r = sqlx::query("select extract(epoch from (now() - started_at))::float8 / 3600.0, gauge_offset, gauge_per_hour, gauge_per_visit,
                                (select count(*) from public.score_events e where e.festival_id = $1 and e.source = 'booth_visit')
                         from public.game_state where festival_id = $1 and started_at is not null").bind(festival).fetch_optional(pool).await?;
    Ok(r.map_or(0.0, |r| gauge_value(r.get(1), r.get(2), r.get(3), r.get::<Option<f64>, _>(0).unwrap_or(0.0), r.get(4))))
}

pub async fn phase(pool: &PgPool, festival: i64) -> ApiResult<String> {
    Ok(sqlx::query_scalar("select phase from public.game_state where festival_id = $1").bind(festival).fetch_optional(pool).await?.unwrap_or_else(|| "opening".into()))
}

#[allow(clippy::too_many_arguments)]
pub async fn award(tx: &mut Tx<'_>, team: i64, pts: i32, src: &str, src_id: Option<i64>, why: &str, actor: Option<Uuid>, subject: Option<Uuid>, announce: Option<String>) -> ApiResult<()> {
    if pts == 0 { return Ok(()); }
    let festival: i64 = sqlx::query_scalar("update public.teams set score = greatest(0, score + $2) where id = $1 returning festival_id")
        .bind(team).bind(pts as i64).fetch_one(&mut **tx).await?;
    sqlx::query("insert into public.score_events(festival_id, team_id, points, source, source_id, reason, created_by, subject_user) values ($1,$2,$3,$4,$5,$6,$7,$8)")
        .bind(festival).bind(team).bind(pts).bind(src).bind(src_id).bind(why).bind(actor).bind(subject).execute(&mut **tx).await?;
    if let Some(body) = announce { event(tx, festival, Some(team), src, &body).await?; }
    Ok(())
}

pub async fn event(tx: &mut Tx<'_>, festival: i64, team: Option<i64>, kind: &str, body: &str) -> ApiResult<()> {
    sqlx::query("insert into public.game_events(festival_id, team_id, kind, body) values ($1,$2,$3,$4)").bind(festival).bind(team).bind(kind).bind(body).execute(&mut **tx).await?;
    Ok(())
}

pub async fn ensure_kingdom_state(tx: &mut Tx<'_>, team: i64) -> ApiResult<()> {
    sqlx::query("insert into public.kingdom_state(team_id) values ($1) on conflict do nothing").bind(team).execute(&mut **tx).await?;
    Ok(())
}

pub struct Mission { pub id: i64, pub festival: i64, pub key: String, pub seq: i32, pub title: String, pub kind: String, pub points: i32, pub players: i32, pub secret: serde_json::Value }

pub async fn load_mission(tx: &mut Tx<'_>, id: i64) -> ApiResult<Mission> {
    let r = sqlx::query("select id, festival_id, kingdom_key, seq, title, kind, points, required_players, secret_config from public.missions where id = $1").bind(id)
        .fetch_optional(&mut **tx).await?.ok_or_else(|| ApiError::bad("없는 미션입니다."))?;
    Ok(Mission { id: r.get(0), festival: r.get(1), key: r.get(2), seq: r.get(3), title: r.get(4), kind: r.get(5), points: r.get(6), players: r.get(7), secret: r.get(8) })
}

/// The caller's own kingdom, a running game, and the previous mission solved.
pub async fn ensure_playable(tx: &mut Tx<'_>, me: &Me, m: &Mission) -> ApiResult<()> {
    if me.key.as_deref() != Some(m.key.as_str()) || me.festival != m.festival { return Err(ApiError::forbidden()); }
    let phase: String = sqlx::query_scalar("select phase from public.game_state where festival_id = $1").bind(m.festival).fetch_optional(&mut **tx).await?.unwrap_or_else(|| "opening".into());
    if matches!(phase.as_str(), "opening" | "ended") { return Err(ApiError::bad("지금은 미션을 진행할 수 없어요.")); }
    if m.seq > 1 {
        let prev: bool = sqlx::query_scalar("select exists(select 1 from public.mission_progress p join public.missions pm on pm.id = p.mission_id
            where pm.festival_id = $1 and pm.kingdom_key = $2 and pm.seq = $3 and p.team_id = $4 and p.status = 'done')")
            .bind(m.festival).bind(&m.key).bind(m.seq - 1).bind(me.team).fetch_one(&mut **tx).await?;
        if !prev { return Err(ApiError::bad("이전 미션을 먼저 해결해야 해요.")); }
    }
    Ok(())
}

pub async fn is_done(tx: &mut Tx<'_>, mission: i64, team: i64) -> ApiResult<bool> {
    Ok(sqlx::query_scalar("select exists(select 1 from public.mission_progress where mission_id = $1 and team_id = $2 and status = 'done')").bind(mission).bind(team).fetch_one(&mut **tx).await?)
}

pub async fn scanned_slots(tx: &mut Tx<'_>, mission: i64, team: i64) -> ApiResult<Vec<i32>> {
    Ok(sqlx::query_scalar("select distinct slot from public.mission_checkins where mission_id = $1 and team_id = $2 order by 1").bind(mission).bind(team).fetch_all(&mut **tx).await?)
}

pub async fn party_size(tx: &mut Tx<'_>, mission: i64, team: i64) -> ApiResult<i64> {
    Ok(sqlx::query_scalar("select count(distinct user_id) from public.mission_checkins where mission_id = $1 and team_id = $2").bind(mission).bind(team).fetch_one(&mut **tx).await?)
}

/// Marks the mission solved once, pays out, and reveals the truth on the 5th mission. Returns false if it was already solved.
pub async fn complete(tx: &mut Tx<'_>, m: &Mission, team: i64, actor: Option<Uuid>) -> ApiResult<bool> {
    let done = sqlx::query("insert into public.mission_progress(mission_id, team_id, status, completed_at) values ($1,$2,'done',now())
                            on conflict (mission_id, team_id) do update set status = 'done', completed_at = now() where public.mission_progress.status <> 'done'")
        .bind(m.id).bind(team).execute(&mut **tx).await?.rows_affected();
    if done == 0 { return Ok(false); }
    award(tx, team, m.points, "theme_mission", Some(m.id), &m.title, actor, None, Some(format!("{} 왕국이 테마 미션 {}을(를) 해결했어요!", m.key, m.seq))).await?;
    if m.seq == 5 {
        ensure_kingdom_state(tx, team).await?;
        sqlx::query("update public.kingdom_state set truth_unlocked = true where team_id = $1").bind(team).execute(&mut **tx).await?;
    }
    Ok(true)
}

/// Booth participation scoring (+10 once per student per booth, 400 cap per booth per kingdom, council sub-mission at 5/10/15/20).
pub async fn on_checkin(tx: &mut Tx<'_>, festival: i64, booth: i64, user: Uuid) -> ApiResult<()> {
    let phase: Option<String> = sqlx::query_scalar("select phase from public.game_state where festival_id = $1").bind(festival).fetch_optional(&mut **tx).await?;
    if !matches!(phase.as_deref(), Some("free" | "dusk")) { return Ok(()); }
    let team: Option<i64> = sqlx::query_scalar("select t.id from public.teams t join public.team_members tm on tm.team_id = t.id where tm.user_id = $1 and t.festival_id = $2 and t.kingdom_key is not null")
        .bind(user).bind(festival).fetch_optional(&mut **tx).await?;
    let Some(team) = team else { return Ok(()) };
    let vanished: bool = sqlx::query_scalar("select exists(select 1 from public.vanished_users where festival_id = $1 and user_id = $2)").bind(festival).bind(user).fetch_one(&mut **tx).await?;
    if vanished { return Ok(()); }
    let first: bool = sqlx::query_scalar("select not exists(select 1 from public.score_events where team_id = $1 and source = 'booth_visit' and source_id = $2 and subject_user = $3)")
        .bind(team).bind(booth).bind(user).fetch_one(&mut **tx).await?;
    let used: i64 = sqlx::query_scalar("select count(*) from public.score_events where team_id = $1 and source = 'booth_visit' and source_id = $2").bind(team).bind(booth).fetch_one(&mut **tx).await?;
    if !first || used >= 40 { return Ok(()); }
    award(tx, team, 10, "booth_visit", Some(booth), "부스 참여", Some(user), Some(user), None).await?;
    let council: bool = sqlx::query_scalar("select coalesce((settings->>'student_council')::boolean, false) from public.booths where id = $1").bind(booth).fetch_optional(&mut **tx).await?.unwrap_or(false);
    if council {
        let n: i64 = sqlx::query_scalar("select count(distinct subject_user) from public.score_events e join public.booths b on b.id = e.source_id
            where e.team_id = $1 and e.source = 'booth_visit' and coalesce((b.settings->>'student_council')::boolean, false)").bind(team).fetch_one(&mut **tx).await?;
        if matches!(n, 5 | 10 | 15 | 20) {
            let paid: bool = sqlx::query_scalar("select exists(select 1 from public.score_events where team_id = $1 and source = 'sub_mission' and source_id = $2)").bind(team).bind(n).fetch_one(&mut **tx).await?;
            if !paid { award(tx, team, 600, "sub_mission", Some(n), "서브 미션", None, None, Some(format!("서브 미션 달성! 학생회 부스 {n}명 해결"))).await?; }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gauge_rises_with_time_and_falls_with_visits() {
        assert_eq!(gauge_value(0.0, 20.0, 0.05, 2.0, 0), 40.0);
        assert_eq!(gauge_value(0.0, 20.0, 0.05, 2.0, 200), 30.0);
    }
    #[test]
    fn gauge_is_clamped() {
        assert_eq!(gauge_value(0.0, 20.0, 0.05, 10.0, 0), 100.0);
        assert_eq!(gauge_value(0.0, 20.0, 0.05, 0.0, 500), 0.0);
    }
    #[test]
    fn answers_ignore_spacing_and_case() { assert_eq!(norm(" 34 152 "), "34152"); assert_eq!(norm("AbC"), "abc"); }
}
