//! Table access for the app screens (booths, programs, queue, ...). Tables are allow-listed, identifiers are validated,
//! values are always bound as JSON, and every statement runs under the caller's role so RLS decides what is allowed.
use crate::{AppState, auth::OptionalUser, db::{begin_as, map_db_error}, error::{ApiError, ApiResult}};
use axum::{Json, Router, extract::State, routing::post};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::types::Json as SqlJson;

pub fn router() -> Router<AppState> { Router::new().route("/db", post(query)) }

const TABLES: &[&str] = &["categories", "programs", "booths", "teams", "announcements", "inventory_items", "queue_entries", "reports", "team_members",
    "festival_members", "festival_member_roles", "festivals", "profiles", "booth_ratings", "booth_ads", "checkins", "booth_members"];

#[derive(Deserialize)]
struct Cond { col: String, op: String, #[serde(default)] val: Value }

#[derive(Deserialize)]
struct Embed { r#as: String, table: String, fk: String, columns: Vec<String> }

#[derive(Deserialize)]
struct Req {
    table: String, op: String,
    #[serde(default)] select: Vec<String>,
    #[serde(default)] r#where: Vec<Cond>,
    #[serde(default)] or: Vec<Cond>,
    #[serde(default)] order: Vec<(String, String)>,
    limit: Option<i64>,
    #[serde(default)] count: bool,
    values: Option<Value>,
    #[serde(default)] on_conflict: Vec<String>,
    #[serde(default)] embed: Vec<Embed>,
}

fn ident(s: &str) -> ApiResult<&str> {
    let ok = !s.is_empty() && s.len() <= 40 && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_') && !s.starts_with(|c: char| c.is_ascii_digit());
    if ok { Ok(s) } else { Err(ApiError::bad("잘못된 요청이에요.")) }
}

fn table(s: &str) -> ApiResult<&str> { if TABLES.contains(&s) { Ok(s) } else { Err(ApiError::bad("허용되지 않은 테이블이에요.")) } }

fn cond_sql(tbl: &str, c: &Cond, binds: &mut Vec<Value>) -> ApiResult<String> {
    let col = ident(&c.col)?;
    let cmp = match c.op.as_str() {
        "isnull" => return Ok(format!("t.\"{col}\" is null")),
        "notnull" => return Ok(format!("t.\"{col}\" is not null")),
        "eq" => "=", "neq" => "<>", "gt" => ">", "gte" => ">=", "lt" => "<", "lte" => "<=",
        "in" => {
            let items = c.val.as_array().ok_or_else(|| ApiError::bad("in 조건에는 배열이 필요해요."))?;
            if items.len() > 500 { return Err(ApiError::bad("조건이 너무 많아요.")); }
            binds.push(c.val.clone());
            // jsonb_populate_record coerces each JSON value to the column's own type.
            return Ok(format!("t.\"{col}\" in (select (jsonb_populate_record(null::public.\"{tbl}\", jsonb_build_object('{col}', e))).\"{col}\" from jsonb_array_elements(${}::jsonb) e)", binds.len()));
        }
        _ => return Err(ApiError::bad("지원하지 않는 조건이에요.")),
    };
    binds.push(json!({ col: c.val }));
    Ok(format!("t.\"{col}\" {cmp} (jsonb_populate_record(null::public.\"{tbl}\", ${}::jsonb)).\"{col}\"", binds.len()))
}

fn where_sql(tbl: &str, r: &Req, binds: &mut Vec<Value>) -> ApiResult<String> {
    let mut parts = Vec::new();
    for c in &r.r#where { parts.push(cond_sql(tbl, c, binds)?); }
    if !r.or.is_empty() {
        let any = r.or.iter().map(|c| cond_sql(tbl, c, binds)).collect::<ApiResult<Vec<_>>>()?;
        parts.push(format!("({})", any.join(" or ")));
    }
    Ok(if parts.is_empty() { "true".into() } else { parts.join(" and ") })
}

fn value_columns(v: &Option<Value>) -> ApiResult<Vec<String>> {
    let obj = v.as_ref().and_then(Value::as_object).ok_or_else(|| ApiError::bad("values가 필요해요."))?;
    if obj.is_empty() { return Err(ApiError::bad("values가 비어 있어요.")); }
    obj.keys().map(|k| ident(k).map(str::to_string)).collect()
}

async fn query(State(s): State<AppState>, user: OptionalUser, Json(r): Json<Req>) -> ApiResult<Json<Value>> {
    let tbl = table(&r.table)?;
    // The values payload is always $1 for writes, so it is bound before any WHERE placeholder is numbered.
    let mut binds: Vec<Value> = if matches!(r.op.as_str(), "insert" | "update") { vec![r.values.clone().unwrap_or_default()] } else { Vec::new() };
    let wh = where_sql(tbl, &r, &mut binds)?;
    let sql = match r.op.as_str() {
        "select" if r.count => format!("select to_jsonb(count(*)) from public.\"{tbl}\" t where {wh}"),
        "select" => {
            let cols = if r.select.is_empty() || r.select == ["*"] { "t.*".to_string() } else { r.select.iter().map(|c| ident(c).map(|c| format!("t.\"{c}\""))).collect::<ApiResult<Vec<_>>>()?.join(", ") };
            let mut extra = String::new();
            for e in &r.embed {
                let (et, fk, alias) = (table(&e.table)?, ident(&e.fk)?, ident(&e.r#as)?);
                let ec = if e.columns == ["*"] { "*".to_string() } else { e.columns.iter().map(|c| ident(c).map(|c| format!("\"{c}\""))).collect::<ApiResult<Vec<_>>>()?.join(", ") };
                extra += &format!(", (select to_jsonb(e) from (select {ec} from public.\"{et}\" b where b.id = t.\"{fk}\") e) as \"{alias}\"");
            }
            let order = r.order.iter().map(|(c, d)| ident(c).map(|c| format!("t.\"{c}\" {}", if d == "desc" { "desc" } else { "asc" }))).collect::<ApiResult<Vec<_>>>()?;
            let order = if order.is_empty() { String::new() } else { format!(" order by {}", order.join(", ")) };
            let limit = r.limit.map_or(String::new(), |n| format!(" limit {}", n.clamp(1, 1000)));
            format!("select coalesce(jsonb_agg(to_jsonb(x)), '[]'::jsonb) from (select {cols}{extra} from public.\"{tbl}\" t where {wh}{order}{limit}) x")
        }
        "insert" => {
            let cols = value_columns(&r.values)?;
            let list = cols.iter().map(|c| format!("\"{c}\"")).collect::<Vec<_>>().join(", ");
            let conflict = if r.on_conflict.is_empty() { String::new() } else {
                let keys = r.on_conflict.iter().map(|c| ident(c).map(|c| format!("\"{c}\""))).collect::<ApiResult<Vec<_>>>()?.join(", ");
                let sets = cols.iter().filter(|c| !r.on_conflict.contains(c)).map(|c| format!("\"{c}\" = excluded.\"{c}\"")).collect::<Vec<_>>().join(", ");
                format!(" on conflict ({keys}) do update set {sets}")
            };
            format!("with ins as (insert into public.\"{tbl}\" ({list}) select {list} from jsonb_populate_record(null::public.\"{tbl}\", $1::jsonb){conflict} returning to_jsonb(public.\"{tbl}\".*) as row) select coalesce(jsonb_agg(row), '[]'::jsonb) from ins")
        }
        "update" | "delete" => {
            if r.r#where.is_empty() && r.or.is_empty() { return Err(ApiError::bad("조건 없는 수정·삭제는 허용되지 않아요.")); }
            if r.op == "delete" {
                format!("with del as (delete from public.\"{tbl}\" t where {wh} returning to_jsonb(t.*) as row) select coalesce(jsonb_agg(row), '[]'::jsonb) from del")
            } else {
                let cols = value_columns(&r.values)?;
                let sets = cols.iter().map(|c| format!("\"{c}\" = r.\"{c}\"")).collect::<Vec<_>>().join(", ");
                format!("with upd as (update public.\"{tbl}\" t set {sets} from jsonb_populate_record(null::public.\"{tbl}\", $1::jsonb) r where {wh} returning to_jsonb(t.*) as row) select coalesce(jsonb_agg(row), '[]'::jsonb) from upd")
            }
        }
        _ => return Err(ApiError::bad("지원하지 않는 작업이에요.")),
    };
    let mut tx = begin_as(&s.pool, user.0).await?;
    // audited: table is allow-listed, identifiers pass ident(), every value is a bound parameter.
    let mut q = sqlx::query_scalar::<_, SqlJson<Value>>(sqlx::AssertSqlSafe(sql));
    for b in &binds { q = q.bind(SqlJson(b.clone())); }
    let SqlJson(data) = q.fetch_one(&mut *tx).await.map_err(map_db_error)?;
    tx.commit().await?;
    Ok(Json(json!({ "data": data })))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn cond(col: &str, op: &str, val: Value) -> Cond { Cond { col: col.into(), op: op.into(), val } }

    #[test]
    fn identifiers_reject_injection() {
        for bad in ["id; drop table x", "id\"", "Id", "1id", "a-b", "", "a'b"] { assert!(ident(bad).is_err(), "{bad}"); }
        assert!(ident("festival_id").is_ok());
    }
    #[test]
    fn unknown_tables_are_rejected() {
        assert!(table("auth.users").is_err() && table("score_events; --").is_err() && table("booths").is_ok());
    }
    #[test]
    fn values_never_enter_the_sql_text() {
        let mut binds = vec![];
        let sql = cond_sql("booths", &cond("name", "eq", json!("x' or 1=1 --")), &mut binds).unwrap();
        assert!(!sql.contains("or 1=1") && binds.len() == 1);
    }
    #[test]
    fn bad_column_or_operator_is_rejected() {
        let mut binds = vec![];
        assert!(cond_sql("booths", &cond("name\" or true --", "eq", json!(1)), &mut binds).is_err());
        assert!(cond_sql("booths", &cond("name", "like", json!(1)), &mut binds).is_err());
    }
}
