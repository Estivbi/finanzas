//! Arranque del servidor local de `finanzas`.
//!
//! Invariantes de seguridad:
//! - Escucha exclusivamente en `127.0.0.1` (nunca en interfaces externas) y no abre CORS.
//! - La base de datos SQLite vive fuera del repositorio (`FINANZAS_DATA_DIR` o
//!   `~/Library/Application Support/finanzas/finanzas.db`).

mod almacen;
mod api;
mod estaticos;
mod llm;

use std::env;
use std::fs;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::{Command, ExitCode};
use std::time::{SystemTime, UNIX_EPOCH};

use chrono::DateTime;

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

    // Subcomando ligero: `servidor backup <carpeta_destino>`
    let mut args = env::args().skip(1);
    if args.next().as_deref() == Some("backup") {
        let Some(carpeta) = args.next() else {
            eprintln!("Uso: servidor backup <carpeta_destino>");
            return ExitCode::FAILURE;
        };
        return ejecutar_backup(&almacen, PathBuf::from(carpeta));
    }

    let direccion = SocketAddr::from(([127, 0, 0, 1], puerto));
    let listener = match tokio::net::TcpListener::bind(direccion).await {
        Ok(l) => l,
        Err(err) => {
            eprintln!("No se pudo enlazar en {direccion}: {err}");
            return ExitCode::FAILURE;
        }
    };

    let llm_config = llm::ConfigLlm::desde_entorno();
    let url = format!("http://{direccion}");
    eprintln!("finanzas v{} escuchando en {url}", nucleo::VERSION);
    eprintln!("Base de datos: {}", ruta_bd.display());
    if let Some(cfg) = &llm_config {
        let est = cfg.estado();
        eprintln!(
            "Asistente IA: activo (modelo={}, local={})",
            cfg.modelo, est.proveedor_local
        );
    } else {
        eprintln!("Asistente IA: desactivado (modo offline)");
    }

    if env::var("FINANZAS_NO_BROWSER").as_deref() != Ok("1") {
        abrir_navegador(&url);
    }

    if let Err(err) = axum::serve(listener, api::router(almacen, llm_config)).await {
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

fn ejecutar_backup(almacen: &Almacen, carpeta_destino: PathBuf) -> ExitCode {
    if let Err(err) = fs::create_dir_all(&carpeta_destino) {
        eprintln!("No se pudo crear la carpeta de copia de seguridad: {err}");
        return ExitCode::FAILURE;
    }

    let segs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let marca = DateTime::from_timestamp(segs, 0)
        .map(|dt| dt.format("%Y%m%d-%H%M%S").to_string())
        .unwrap_or_else(|| "copia".to_string());

    let destino = carpeta_destino.join(format!("finanzas-backup-{marca}.db"));
    if let Err(err) = almacen.copiar_seguridad(&destino) {
        eprintln!("No se pudo crear la copia de seguridad: {err}");
        return ExitCode::FAILURE;
    }

    println!("Copia de seguridad creada en: {}", destino.display());
    ExitCode::SUCCESS
}
