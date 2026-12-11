mod app;
mod db;
mod imaging;

use topcoat::router::{BodyLimit, Router, RouterBuilderDiscoverExt};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let pool = db::conectar().await?;
    println!("Postgres conectado; subindo servidor (HOST/PORT, padrão 127.0.0.1:3000)");

    let router = Router::builder()
        .with(pool)
        // Corpo máximo aceito em qualquer rota (o upload define o seu próprio limite).
        .with(BodyLimit::max(64 * 1024))
        .discover()
        .build();

    topcoat::start(router)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    Ok(())
}
