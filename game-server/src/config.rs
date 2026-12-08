pub struct Config {
    pub database_url: String,
    pub jwt_secret: String,
    pub bind: String,
    pub db_max_connections: u32,
    pub cors_origin: Option<String>,
    pub upload_dir: String,
    pub public_url: String,
}

fn num(name: &str, default: u32) -> u32 { std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(default) }

impl Config {
    pub fn from_env() -> anyhow::Result<Self> {
        Ok(Self {
            database_url: std::env::var("DATABASE_URL")?,
            jwt_secret: std::env::var("JWT_SECRET")?,
            bind: std::env::var("BIND").unwrap_or_else(|_| "0.0.0.0:8080".into()),
            db_max_connections: num("DB_MAX_CONNECTIONS", 20),
            cors_origin: std::env::var("CORS_ORIGIN").ok().filter(|v| !v.is_empty()),
            upload_dir: std::env::var("UPLOAD_DIR").unwrap_or_else(|_| "./uploads".into()),
            public_url: std::env::var("PUBLIC_URL").unwrap_or_default().trim_end_matches('/').to_string(),
        })
    }
}
