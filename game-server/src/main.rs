mod auth;
mod config;
mod db;
mod error;
mod game;
mod limits;
mod seed_files;
mod routes;

use axum::{Router, http::{HeaderValue, StatusCode}, routing::get};
use sqlx::{Executor, postgres::PgPoolOptions};
use std::{collections::HashMap, sync::{Arc, Mutex}, time::{Duration, Instant}};
use tokio::sync::Semaphore;
use tower_http::{compression::CompressionLayer, cors::CorsLayer, limit::RequestBodyLimitLayer, timeout::TimeoutLayer, trace::TraceLayer};

#[derive(Clone)]
pub struct AppState {
    pub pool: sqlx::PgPool,
    pub config: Arc<config::Config>,
    /// bcrypt is CPU heavy; this caps how many hashes run at once so logins cannot starve everything else.
    pub hash_slots: Arc<Semaphore>,
    pub auth_limiter: Arc<limits::RateLimiter>,
    /// Scoreboard payload cached for a second: hundreds of phones/TVs polling cost one query.
    pub board_cache: Arc<Mutex<HashMap<i64, (Instant, serde_json::Value)>>>,
    pub changes: tokio::sync::broadcast::Sender<String>,
}

async fn healthz(axum::extract::State(s): axum::extract::State<AppState>) -> StatusCode {
    if sqlx::query("select 1").execute(&s.pool).await.is_ok() { StatusCode::OK } else { StatusCode::SERVICE_UNAVAILABLE }
}

async fn shutdown() {
    let ctrl_c = async { let _ = tokio::signal::ctrl_c().await; };
    #[cfg(unix)]
    let term = async { if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) { s.recv().await; } };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! { _ = ctrl_c => {}, _ = term => {} }
}

/// Container HEALTHCHECK: the slim image has no curl, so the binary probes its own /healthz.
async fn healthcheck() -> anyhow::Result<()> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let port = std::env::var("BIND").ok().and_then(|b| b.rsplit(':').next().map(str::to_string)).unwrap_or_else(|| "8080".into());
    let mut conn = tokio::time::timeout(Duration::from_secs(2), tokio::net::TcpStream::connect(format!("127.0.0.1:{port}"))).await??;
    conn.write_all(b"GET /healthz HTTP/1.0\r\n\r\n").await?;
    let mut out = String::new();
    conn.read_to_string(&mut out).await?;
    if out.starts_with("HTTP/1.0 200") || out.starts_with("HTTP/1.1 200") { Ok(()) } else { anyhow::bail!("unhealthy") }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    if std::env::args().any(|a| a == "--healthcheck") { return healthcheck().await; }
    tracing_subscriber::fmt::init();
    let config = Arc::new(config::Config::from_env()?);
    let pool = PgPoolOptions::new()
        .max_connections(config.db_max_connections)
        .acquire_timeout(Duration::from_secs(5)) // fail fast under overload instead of queueing forever
        .after_connect(|conn, _| Box::pin(async move { conn.execute("set statement_timeout = '8s'").await.map(|_| ()) }))
        .connect(&config.database_url).await?;
    if std::env::var("RUN_MIGRATIONS").is_ok_and(|v| v == "true") {
        sqlx::migrate!("./migrations").run(&pool).await?;
        tracing::info!("migrations applied");
    }
    seed_files::restore(&pool, &config.upload_dir, &config.public_url).await;
    let cpus = std::thread::available_parallelism().map_or(2, |n| n.get());
    let state = AppState {
        pool, config: config.clone(), hash_slots: Arc::new(Semaphore::new(cpus)),
        auth_limiter: Arc::new(limits::RateLimiter::new(10, Duration::from_secs(60))),
        board_cache: Arc::default(),
        changes: tokio::sync::broadcast::channel(1024).0,
    };
    routes::realtime::spawn_listener(config.database_url.clone(), state.changes.clone());
    let cors = match &config.cors_origin {
        Some(origin) => CorsLayer::new().allow_origin(origin.parse::<HeaderValue>()?).allow_methods(tower_http::cors::Any).allow_headers(tower_http::cors::Any),
        None => CorsLayer::permissive(), // dev only; set CORS_ORIGIN in production
    };
    // Uploaded SVGs must never run script on our origin, so files are served sandboxed and un-sniffable.
    let files = tower::ServiceBuilder::new()
        .layer(tower_http::set_header::SetResponseHeaderLayer::overriding(axum::http::header::CONTENT_SECURITY_POLICY, HeaderValue::from_static("default-src 'none'; style-src 'unsafe-inline'; sandbox")))
        .layer(tower_http::set_header::SetResponseHeaderLayer::overriding(axum::http::header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff")))
        .layer(tower_http::set_header::SetResponseHeaderLayer::if_not_present(axum::http::header::CACHE_CONTROL, HeaderValue::from_static("public, max-age=3600")))
        .service(tower_http::services::ServeDir::new(&config.upload_dir));
    let app = Router::new()
        .route("/healthz", get(healthz))
        .nest_service("/files", files)
        .nest("/api", routes::auth::router().merge(routes::game::router()).merge(routes::game_admin::router()).merge(routes::minigame::router()).merge(routes::cats::router()).merge(routes::db::router()).merge(routes::rpc::router()).merge(routes::realtime::router()).merge(routes::upload::router()))
        .layer(cors)
        .layer(CompressionLayer::new())
        .layer(RequestBodyLimitLayer::new(12 * 1024 * 1024))
        .layer(TimeoutLayer::with_status_code(StatusCode::REQUEST_TIMEOUT, Duration::from_secs(15)))
        .layer(TraceLayer::new_for_http())
        .with_state(state);
    let listener = tokio::net::TcpListener::bind(&config.bind).await?;
    tracing::info!("listening on {}", config.bind);
    axum::serve(listener, app).with_graceful_shutdown(shutdown()).await?;
    Ok(())
}
