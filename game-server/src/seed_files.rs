//! 옛 Supabase Storage에 있던 이미지 4개를 새 서버로 옮긴다. 파일이 없을 때만 쓰고, URL이 비어 있을 때만 채워서 몇 번 시작해도 안전하다.
use sqlx::PgPool;

const FILES: [(&str, &[u8]); 4] = [
    ("avatars/ce71b3ca-4041-4fe9-abe9-e8e036312a1e/avatar.png", include_bytes!("../seed-files/avatars/ce71b3ca-4041-4fe9-abe9-e8e036312a1e/avatar.png")),
    ("booth-assets/2/1/cover.png", include_bytes!("../seed-files/booth-assets/2/1/cover.png")),
    ("booth-assets/2/1/logo.jpeg", include_bytes!("../seed-files/booth-assets/2/1/logo.jpeg")),
    ("team-logos/2/3/logo.png", include_bytes!("../seed-files/team-logos/2/3/logo.png")),
];

pub async fn restore(pool: &PgPool, dir: &str, public_url: &str) {
    for (rel, bytes) in FILES {
        let path = std::path::Path::new(dir).join(rel);
        if path.exists() { continue; }
        if let Some(parent) = path.parent() { let _ = tokio::fs::create_dir_all(parent).await; }
        if let Err(e) = tokio::fs::write(&path, bytes).await { tracing::warn!("seed file {rel}: {e}"); }
    }
    let url = |rel: &str| format!("{public_url}/files/{rel}");
    let q = [
        ("update public.profiles set avatar_url = $1 where id = 'ce71b3ca-4041-4fe9-abe9-e8e036312a1e' and avatar_url is null", url("avatars/ce71b3ca-4041-4fe9-abe9-e8e036312a1e/avatar.png")),
        ("update public.teams set logo_url = $1 where id = 3 and logo_url is null", url("team-logos/2/3/logo.png")),
        ("update public.booths set logo_url = $1 where id = 1 and logo_url is null", url("booth-assets/2/1/logo.jpeg")),
        ("update public.booths set cover_url = $1 where id = 1 and cover_url is null", url("booth-assets/2/1/cover.png")),
    ];
    for (sql, v) in q { if let Err(e) = sqlx::query(sql).bind(v).execute(pool).await { tracing::warn!("seed file url: {e}"); } }
}
