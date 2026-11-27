//! Servicio de activos estáticos del frontend React embebidos en el binario.
//!
//! Usa `rust-embed` apuntando a `web/dist` (compilado con `npm run build`) y un
//! mapa MIME mínimo por extensión para evitar dependencias adicionales.

use axum::body::Body;
use axum::http::{Response, StatusCode, Uri, header};
use rust_embed::Embed;

#[derive(Embed)]
#[folder = "../../web/dist"]
struct Estaticos;

fn tipo_mime(ruta: &str) -> &'static str {
    match ruta.rsplit('.').next().unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "application/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "ico" => "image/x-icon",
        "json" => "application/json; charset=utf-8",
        _ => "application/octet-stream",
    }
}

fn respuesta_archivo(ruta: &str, bytes: Vec<u8>) -> Response<Body> {
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, tipo_mime(ruta))
        .body(Body::from(bytes))
        .unwrap_or_else(|_| Response::new(Body::empty()))
}

/// Sirve el activo solicitado desde `web/dist` o hace fallback a `index.html`.
pub async fn servir_estatico(uri: Uri) -> Response<Body> {
    let ruta = uri.path().trim_start_matches('/');
    let objetivo = if ruta.is_empty() { "index.html" } else { ruta };

    if let Some(archivo) = Estaticos::get(objetivo) {
        return respuesta_archivo(objetivo, archivo.data.into_owned());
    }

    // No hacer fallback a HTML si falta un recurso bajo `assets/`.
    if !objetivo.starts_with("assets/")
        && let Some(index) = Estaticos::get("index.html")
    {
        return respuesta_archivo("index.html", index.data.into_owned());
    }

    Response::builder()
        .status(StatusCode::NOT_FOUND)
        .body(Body::from("Recurso no encontrado"))
        .unwrap_or_else(|_| Response::new(Body::empty()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn sirve_index_html_embebido_y_404_para_asset_inexistente() {
        let resp_ok = servir_estatico("/".parse().expect("uri raíz")).await;
        assert_eq!(resp_ok.status(), StatusCode::OK);
        assert_eq!(
            resp_ok
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok()),
            Some("text/html; charset=utf-8")
        );

        let resp_404 = servir_estatico("/assets/no-existe.js".parse().expect("uri 404")).await;
        assert_eq!(resp_404.status(), StatusCode::NOT_FOUND);
    }
}
