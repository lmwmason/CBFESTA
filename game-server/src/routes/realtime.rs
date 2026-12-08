//! Server-sent change pings. One Postgres LISTEN connection fans out to every browser, so viewers cost no DB load.
use crate::AppState;
use axum::{Router, extract::{Query, State}, response::sse::{Event, KeepAlive, Sse}, routing::get};
use serde::Deserialize;
use serde_json::Value;
use std::{convert::Infallible, time::Duration};
use tokio::sync::broadcast;
use tokio_stream::{Stream, StreamExt, wrappers::{BroadcastStream, errors::BroadcastStreamRecvError}};

pub fn router() -> Router<AppState> { Router::new().route("/events", get(events)) }

#[derive(Deserialize)]
struct Scope { festival: Option<i64>, booth: Option<i64> }

async fn events(State(s): State<AppState>, Query(q): Query<Scope>) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let stream = BroadcastStream::new(s.changes.subscribe()).filter_map(move |msg| match msg {
        Ok(raw) => {
            let v: Value = serde_json::from_str(&raw).ok()?;
            let hit = q.festival.is_some_and(|f| v["f"].as_i64() == Some(f)) || q.booth.is_some_and(|b| v["b"].as_i64() == Some(b));
            hit.then(|| Ok(Event::default().event("change").data(v["t"].as_str().unwrap_or("").to_string())))
        }
        // A slow client missed pings: tell it to refetch everything rather than silently show stale data.
        Err(BroadcastStreamRecvError::Lagged(_)) => Some(Ok(Event::default().event("resync").data(""))),
    });
    Sse::new(stream).keep_alive(KeepAlive::new().interval(Duration::from_secs(20)))
}

/// Keeps one LISTEN connection alive forever, reconnecting with a pause on failure.
pub fn spawn_listener(database_url: String, tx: broadcast::Sender<String>) {
    tokio::spawn(async move {
        loop {
            match sqlx::postgres::PgListener::connect(&database_url).await {
                Ok(mut l) => {
                    if l.listen("changes").await.is_ok() {
                        while let Ok(n) = l.recv().await { let _ = tx.send(n.payload().to_string()); }
                    }
                    tracing::warn!("change listener dropped, reconnecting");
                }
                Err(e) => tracing::error!("change listener connect failed: {e}"),
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    });
}
