//! Runs queries as the signed-in user so the existing row-level-security policies keep enforcing permissions.
use crate::error::ApiError;
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

pub async fn begin_as(pool: &PgPool, user: Option<Uuid>) -> Result<Transaction<'static, Postgres>, ApiError> {
    let mut tx = pool.begin().await?;
    // set local: the role and claims vanish when the transaction ends, so pooled connections never leak identity.
    match user {
        Some(id) => {
            sqlx::query("set local role authenticated").execute(&mut *tx).await?;
            sqlx::query("select set_config('request.jwt.claim.sub', $1, true), set_config('request.jwt.claims', $2, true)")
                .bind(id.to_string()).bind(format!("{{\"sub\":\"{id}\",\"role\":\"authenticated\"}}")).execute(&mut *tx).await?;
        }
        None => { sqlx::query("set local role anon").execute(&mut *tx).await?; }
    }
    Ok(tx)
}

/// RLS violations and constraint errors are the caller's mistake, not a server fault.
pub fn map_db_error(e: sqlx::Error) -> ApiError {
    if let sqlx::Error::Database(d) = &e {
        let code = d.code().unwrap_or_default();
        return match code.as_ref() {
            "42501" => ApiError::forbidden(),
            "23505" => ApiError::conflict("이미 존재하는 값이에요."),
            "23503" | "23502" | "23514" | "22P02" | "22003" | "22007" | "22001" => ApiError::bad(d.message().to_string()),
            "P0001" => ApiError::bad(d.message().to_string()), // raise exception from the SQL functions carries a user-facing message
            _ => { tracing::error!("db: {e}"); ApiError(axum::http::StatusCode::INTERNAL_SERVER_ERROR, "Database error".into()) }
        };
    }
    e.into()
}
