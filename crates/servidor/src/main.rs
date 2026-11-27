//! Arranque del servidor local de `finanzas`.
//!
//! Invariantes de seguridad:
//! - Escucha exclusivamente en `127.0.0.1` (nunca en interfaces externas) y no abre CORS.
//! - La base de datos SQLite vive fuera del repositorio (`FINANZAS_DATA_DIR` o
//!   `~/Library/Application Support/finanzas/finanzas.db`).

mod almacen;
mod api;
mod estaticos;

use std::env;
use std::fs;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::{Command, ExitCode};

use crate::almacen::Almacen;

const PUERTO_POR_DEFECTO: u16 = 3000;

fn resolver_ruta_bd() -> Result<PathBuf, String> {
    let directorio = if let Ok(dir) = env::var("FINANZAS_DATA_DIR") {
        PathBuf::from(dir)
    } else {
        let home = env::var("HOME")
            .map_err(|_| "no se encontró la variable HOME ni FINANZAS_DATA_DIR".to_string())?;
        PathBuf::from(home)
            .join("Library")
            .join("Application Support")
            .join("finanzas")
    };

    fs::create_dir_all(&directorio)
        .map_err(|err| format!("no se pudo crear el directorio de datos: {err}"))?;

    Ok(directorio.join("finanzas.db"))
}

fn resolver_puerto() -> Result<u16, String> {
    match env::var("FINANZAS_PORT") {
        Ok(val) => val
            .parse::<u16>()
            .map_err(|_| "FINANZAS_PORT debe ser un número de puerto válido".to_string()),
        Err(_) => Ok(PUERTO_POR_DEFECTO),
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    let ruta_bd = match resolver_ruta_bd() {
        Ok(r) => r,
        Err(msg) => {
            eprintln!("Error de configuración: {msg}");
            return ExitCode::FAILURE;
        }
    };

    let puerto = match resolver_puerto() {
        Ok(p) => p,
        Err(msg) => {
            eprintln!("Error de configuración: {msg}");
            return ExitCode::FAILURE;
        }
    };

    let almacen = match Almacen::abrir(&ruta_bd) {
        Ok(a) => a,
        Err(err) => {
            eprintln!("No se pudo inicializar SQLite: {err}");
            return ExitCode::FAILURE;
        }
    };

    let direccion = SocketAddr::from(([127, 0, 0, 1], puerto));
    let listener = match tokio::net::TcpListener::bind(direccion).await {
        Ok(l) => l,
        Err(err) => {
            eprintln!("No se pudo enlazar en {direccion}: {err}");
            return ExitCode::FAILURE;
        }
    };

    let url = format!("http://{direccion}");
    eprintln!("finanzas v{} escuchando en {url}", nucleo::VERSION);

    if env::var("FINANZAS_NO_BROWSER").as_deref() != Ok("1") {
        abrir_navegador(&url);
    }

    if let Err(err) = axum::serve(listener, api::router(almacen)).await {
        eprintln!("Error del servidor HTTP: {err}");
        return ExitCode::FAILURE;
    }

    ExitCode::SUCCESS
}

/// Abre la URL local en el navegador por defecto en macOS sin crates externos.
fn abrir_navegador(url: &str) {
    #[cfg(target_os = "macos")]
    {
        let _ = Command::new("open").arg(url).spawn();
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = url;
    }
}
