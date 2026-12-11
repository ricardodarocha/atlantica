use serde::Serialize;
use sqlx::{PgPool, Row};
use topcoat::{
    Result,
    context::{Cx, context},
    router::{
        BodyLimit, HeaderMap, HeaderName, HeaderValue, StatusCode,
        content::{Css, Js, Json, multipart::Multipart},
        error::{RouterErrorExt, not_found},
        path_param,
        request::headers,
        route, page,
    },
    view::{View, view},
};

use crate::imaging::{self, ErroImagem};

/// Corpo máximo aceito no upload. O limite de 2 MB vale para a imagem
/// *armazenada*: arquivos maiores que isso são aceitos até este teto e reduzidos.
const UPLOAD_BODY_LIMIT: usize = 25 * 1024 * 1024;

path_param!(entidade);
path_param!(identificador);
path_param!(recurso);
path_param!(tamanho);

fn db(cx: &Cx) -> &PgPool {
    context::<PgPool>(cx)
}

fn segmento_valido(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        && s != "."
        && s != ".."
}

// ---------------------------------------------------------------- GET ----

#[route(GET "/res/{entidade}/{identificador}/{recurso}")]
async fn get_padrao(cx: &Cx) -> Result<(StatusCode, HeaderMap, Vec<u8>)> {
    servir(cx, None).await
}

#[route(GET "/res/{entidade}/{identificador}/{recurso}/{tamanho}")]
async fn get_tamanho(cx: &Cx) -> Result<(StatusCode, HeaderMap, Vec<u8>)> {
    servir(cx, Some(tamanho(cx))).await
}

async fn servir(cx: &Cx, pedido: Option<&str>) -> Result<(StatusCode, HeaderMap, Vec<u8>)> {
    // Sem tamanho => padrão. Com tamanho => miniatura (`padrao` também é aceito).
    let miniatura = match pedido {
        None | Some("padrao") => false,
        Some("miniatura") => true,
        Some(_) => return Err(not_found().into()),
    };
    let (e, i, r) = (entidade(cx), identificador(cx), recurso(cx));
    if !(segmento_valido(e) && segmento_valido(i) && segmento_valido(r)) {
        return Err(not_found().into());
    }

    // Revalidação barata: se o ETag bate, nem lê o BYTEA.
    let versao: i64 = sqlx::query_scalar(
        "SELECT versao FROM fotos WHERE entidade = $1 AND identificador = $2 AND recurso = $3",
    )
    .bind(e)
    .bind(i)
    .bind(r)
    .fetch_optional(db(cx))
    .await
    .map_err(topcoat::Error::from)?
    .ok_or_not_found()?;

    let etag = format!("\"v{versao}-{}\"", if miniatura { "m" } else { "p" });
    let mut h = HeaderMap::new();
    h.insert(HeaderName::from_static("etag"), HeaderValue::from_str(&etag).unwrap());
    h.insert(
        HeaderName::from_static("cache-control"),
        HeaderValue::from_static("public, no-cache"),
    );

    let bateu = headers(cx)
        .get("if-none-match")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.split(',').any(|t| t.trim() == etag));
    if bateu {
        return Ok((StatusCode::NOT_MODIFIED, h, Vec::new()));
    }

    let sql = if miniatura {
        "SELECT 'image/jpeg' AS ct, miniatura AS dados FROM fotos \
         WHERE entidade = $1 AND identificador = $2 AND recurso = $3"
    } else {
        "SELECT content_type AS ct, padrao AS dados FROM fotos \
         WHERE entidade = $1 AND identificador = $2 AND recurso = $3"
    };
    let linha = sqlx::query(sql)
        .bind(e)
        .bind(i)
        .bind(r)
        .fetch_optional(db(cx))
        .await
        .map_err(topcoat::Error::from)?
        .ok_or_not_found()?;
    let ct: String = linha.get("ct");
    let dados: Vec<u8> = linha.get("dados");

    h.insert(
        HeaderName::from_static("content-type"),
        HeaderValue::from_str(&ct).unwrap(),
    );
    Ok((StatusCode::OK, h, dados))
}

// --------------------------------------------------------------- POST ----

#[derive(Serialize, Default)]
struct Resposta {
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    erro: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    criada: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reduzida: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    versao: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    padrao: Option<InfoVariante>,
    #[serde(skip_serializing_if = "Option::is_none")]
    miniatura: Option<InfoVariante>,
}

#[derive(Serialize)]
struct InfoVariante {
    url: String,
    bytes: usize,
    largura: u32,
    altura: u32,
    content_type: &'static str,
}

fn erro(status: StatusCode, msg: impl Into<String>) -> Result<(StatusCode, Json<Resposta>)> {
    Ok((
        status,
        Json(Resposta { ok: false, erro: Some(msg.into()), ..Default::default() }),
    ))
}

#[route(POST "/res/{entidade}/{identificador}/{recurso}", with(BodyLimit::max(UPLOAD_BODY_LIMIT)))]
async fn post_padrao(cx: &Cx, multipart: Multipart) -> Result<(StatusCode, Json<Resposta>)> {
    salvar(cx, multipart, None).await
}

/// `{tamanho}` aqui é a largura em pixels em que a variante padrão será salva,
/// por exemplo `/res/produto/ff89181/cover/1920`.
#[route(POST "/res/{entidade}/{identificador}/{recurso}/{tamanho}", with(BodyLimit::max(UPLOAD_BODY_LIMIT)))]
async fn post_tamanho(cx: &Cx, multipart: Multipart) -> Result<(StatusCode, Json<Resposta>)> {
    match tamanho(cx).parse::<u32>() {
        Ok(l) if (LARGURA_MIN..=LARGURA_MAX).contains(&l) => salvar(cx, multipart, Some(l)).await,
        _ => erro(
            StatusCode::BAD_REQUEST,
            format!("tamanho deve ser a largura em pixels, entre {LARGURA_MIN} e {LARGURA_MAX}"),
        ),
    }
}

const LARGURA_MIN: u32 = 16;
const LARGURA_MAX: u32 = 8192;

async fn salvar(
    cx: &Cx,
    mut multipart: Multipart,
    largura: Option<u32>,
) -> Result<(StatusCode, Json<Resposta>)> {
    let (e, i, r) = (entidade(cx), identificador(cx), recurso(cx));
    if !(segmento_valido(e) && segmento_valido(i) && segmento_valido(r)) {
        return erro(
            StatusCode::BAD_REQUEST,
            "entidade, identificador e recurso aceitam só letras, números, '-', '_' e '.' (até 128)",
        );
    }

    // Lê o primeiro campo que seja um arquivo (nome "file" ou qualquer campo com filename).
    let mut arquivo: Option<Vec<u8>> = None;
    while let Some(campo) = multipart.next_field().await? {
        if campo.name() == Some("file") || campo.file_name().is_some() {
            arquivo = Some(campo.bytes().await?.to_vec());
            break;
        }
    }
    let Some(bytes) = arquivo.filter(|b| !b.is_empty()) else {
        return erro(StatusCode::BAD_REQUEST, "envie a imagem no campo multipart \"file\"");
    };

    // Decodificar/redimensionar é CPU pesado: fora do executor assíncrono.
    let processado = tokio::task::spawn_blocking(move || imaging::processar(&bytes, largura))
        .await
        .map_err(topcoat::Error::from)?;

    let p = match processado {
        Ok(p) => p,
        Err(ErroImagem::Invalida(m)) => {
            return erro(StatusCode::UNPROCESSABLE_ENTITY, format!("imagem inválida: {m}"));
        }
        Err(ErroImagem::ImpossivelReduzir) => {
            return erro(
                StatusCode::PAYLOAD_TOO_LARGE,
                "a imagem passa de 2 MB e não foi possível reduzi-la o bastante",
            );
        }
    };

    let linha = sqlx::query(
        r#"
        INSERT INTO fotos (entidade, identificador, recurso, content_type,
                           padrao, padrao_largura, padrao_altura,
                           miniatura, miniatura_largura, miniatura_altura)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
        ON CONFLICT (entidade, identificador, recurso) DO UPDATE SET
            content_type      = EXCLUDED.content_type,
            padrao            = EXCLUDED.padrao,
            padrao_largura    = EXCLUDED.padrao_largura,
            padrao_altura     = EXCLUDED.padrao_altura,
            miniatura         = EXCLUDED.miniatura,
            miniatura_largura = EXCLUDED.miniatura_largura,
            miniatura_altura  = EXCLUDED.miniatura_altura,
            versao            = fotos.versao + 1,
            atualizado_em     = now()
        RETURNING versao, (xmax = 0) AS criada
        "#,
    )
    .bind(e)
    .bind(i)
    .bind(r)
    .bind(p.padrao.content_type)
    .bind(&p.padrao.dados)
    .bind(p.padrao.largura as i32)
    .bind(p.padrao.altura as i32)
    .bind(&p.miniatura.dados)
    .bind(p.miniatura.largura as i32)
    .bind(p.miniatura.altura as i32)
    .fetch_one(db(cx))
    .await
    .map_err(topcoat::Error::from)?;

    let base = format!("/res/{e}/{i}/{r}");
    let criada: bool = linha.get("criada");
    let resposta = Resposta {
        ok: true,
        criada: Some(criada),
        reduzida: Some(p.reduzida),
        versao: Some(linha.get("versao")),
        padrao: Some(InfoVariante {
            url: base.clone(),
            bytes: p.padrao.dados.len(),
            largura: p.padrao.largura,
            altura: p.padrao.altura,
            content_type: p.padrao.content_type,
        }),
        miniatura: Some(InfoVariante {
            url: format!("{base}/miniatura"),
            bytes: p.miniatura.dados.len(),
            largura: p.miniatura.largura,
            altura: p.miniatura.altura,
            content_type: p.miniatura.content_type,
        }),
        erro: None,
    };
    let status = if criada { StatusCode::CREATED } else { StatusCode::OK };
    Ok((status, Json(resposta)))
}

// ------------------------------------------------------- página + assets ----

#[route(GET "/assets/upload.js")]
async fn upload_js(cx: &Cx) -> Result<Js<&'static str>> {
    Ok(Js(include_str!("../web/upload.js")))
}

#[route(GET "/assets/upload.css")]
async fn upload_css(cx: &Cx) -> Result<Css<&'static str>> {
    Ok(Css(include_str!("../web/upload.css")))
}

#[page("/")]
async fn home(cx: &Cx) -> Result<impl View> {
    Ok(view! {
        <!DOCTYPE html>
        <html lang="pt-BR">
            <head>
                <meta charset="utf-8">
                <meta name="viewport" content="width=device-width, initial-scale=1">
                <title>"Servidor de fotos"</title>
                <link rel="stylesheet" href="/assets/upload.css">
                <script src="/assets/upload.js" defer="defer"></script>
            </head>
            <body>
                <main>
                    <h1>"Servidor de fotos"</h1>
                    <p class="sub">
                        "Envie uma imagem para " <code>"/res/{entidade}/{identificador}/{recurso}"</code>
                        ". Se já existir, ela é sobrescrita."
                    </p>

                    <form id="form" autocomplete="off">
                        <div class="grid">
                            <label>"Entidade"
                                <input id="entidade" value="produto" required="required">
                            </label>
                            <label>"Identificador"
                                <input id="identificador" placeholder="ff89181" required="required">
                            </label>
                            <label>"Recurso"
                                <input id="recurso" value="cover" required="required">
                            </label>
                            <label>"Largura (px, opcional)"
                                <input id="tamanho" type="number" min="16" max="8192" placeholder="ex: 1920">
                            </label>
                        </div>

                        <div id="drop" class="drop" tabindex="0">
                            <input id="file" type="file" accept="image/jpeg,image/png,image/gif,image/webp" class="visually">
                            <img id="preview" alt="" class="preview">
                            <p id="drop-text">
                                <strong>"Arraste a foto aqui"</strong> " ou clique para escolher"
                                <br>
                                <small>"JPEG, PNG, GIF ou WebP. Acima de 2 MB a imagem é reduzida automaticamente."</small>
                            </p>
                        </div>

                        <div class="acoes">
                            <button id="enviar" type="submit">"Enviar foto"</button>
                            <progress id="progresso" max="100" value="0" class="oculto"></progress>
                        </div>
                    </form>

                    <section id="resultado" class="oculto" aria-live="polite"></section>
                </main>
            </body>
        </html>
    })
}
