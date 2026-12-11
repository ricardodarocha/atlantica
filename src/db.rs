use sqlx::{PgPool, postgres::PgPoolOptions};

pub async fn conectar() -> anyhow::Result<PgPool> {
    let url = std::env::var("DATABASE_URL")
        .unwrap_or_else(|_| "postgres://postgres:postgres@localhost:5432/fotos".into());
    let pool = PgPoolOptions::new().max_connections(10).connect(&url).await?;
    migrar(&pool).await?;
    Ok(pool)
}

async fn migrar(pool: &PgPool) -> anyhow::Result<()> {
    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS fotos (
            entidade          TEXT        NOT NULL,
            identificador     TEXT        NOT NULL,
            recurso           TEXT        NOT NULL,
            content_type      TEXT        NOT NULL,
            padrao            BYTEA       NOT NULL,
            padrao_largura    INTEGER     NOT NULL,
            padrao_altura     INTEGER     NOT NULL,
            miniatura         BYTEA       NOT NULL,
            miniatura_largura INTEGER     NOT NULL,
            miniatura_altura  INTEGER     NOT NULL,
            versao            BIGINT      NOT NULL DEFAULT 1,
            criado_em         TIMESTAMPTZ NOT NULL DEFAULT now(),
            atualizado_em     TIMESTAMPTZ NOT NULL DEFAULT now(),
            PRIMARY KEY (entidade, identificador, recurso)
        )
        "#,
    )
    .execute(pool)
    .await?;
    Ok(())
}
