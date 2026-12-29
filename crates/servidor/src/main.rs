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

use std::collections::HashMap;
use std::env;
use std::fs;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::{Command, ExitCode};
use std::time::{SystemTime, UNIX_EPOCH};

use chrono::DateTime;

use crate::almacen::Almacen;

const PUERTO_POR_DEFECTO: u16 = 3000;

/// Parsea un archivo `.env` local (formato `CLAVE=VALOR` o `export CLAVE=VALOR`)
/// sin dependencias externas ni `unsafe`.
fn cargar_dotenv_local() -> HashMap<String, String> {
    let Ok(contenido) = fs::read_to_string(".env") else {
        return HashMap::new();
    };
    eprintln!("Configuración local cargada desde .env");
    parsear_dotenv(&contenido)
}

fn parsear_dotenv(contenido: &str) -> HashMap<String, String> {
    let mut mapa = HashMap::new();
    for linea in contenido.lines() {
        let l = linea.trim_start_matches('\u{feff}').trim();
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        let l = l.strip_prefix("export ").map(str::trim).unwrap_or(l);
        let Some((clave, valor_bruto)) = l.split_once('=') else {
            continue;
        };
        let clave = clave.trim();
        let valor_trim = valor_bruto.trim();
        let valor = if let Some(v) = valor_trim
            .strip_prefix('"')
            .and_then(|s| s.strip_suffix('"'))
        {
            v
        } else if let Some(v) = valor_trim
            .strip_prefix('\'')
            .and_then(|s| s.strip_suffix('\''))
        {
            v
        } else {
            // Eliminar comentarios inline (`CLAVE=valor # comentario`) si no está entrecomillado.
            valor_trim
                .split_once(" #")
                .map(|(v, _)| v.trim())
                .unwrap_or(valor_trim)
        };
        if !clave.is_empty() && !valor.is_empty() {
            mapa.insert(clave.to_string(), valor.to_string());
        }
    }
    mapa
}

fn leer_var(clave: &str, env_archivo: &HashMap<String, String>) -> Option<String> {
    env::var(clave)
        .ok()
        .or_else(|| env_archivo.get(clave).cloned())
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

fn resolver_ruta_bd(env_archivo: &HashMap<String, String>) -> Result<PathBuf, String> {
    let directorio = if let Some(dir) = leer_var("FINANZAS_DATA_DIR", env_archivo) {
        PathBuf::from(dir)
    } else if cfg!(target_os = "windows") {
        let base = env::var("APPDATA")
            .or_else(|_| env::var("USERPROFILE"))
            .map_err(|_| {
                "no se encontró la variable APPDATA, USERPROFILE ni FINANZAS_DATA_DIR".to_string()
            })?;
        PathBuf::from(base).join("finanzas")
    } else if cfg!(target_os = "macos") {
        let home = env::var("HOME")
            .map_err(|_| "no se encontró la variable HOME ni FINANZAS_DATA_DIR".to_string())?;
        PathBuf::from(home)
            .join("Library")
            .join("Application Support")
            .join("finanzas")
    } else {
        let home = env::var("HOME")
            .map_err(|_| "no se encontró la variable HOME ni FINANZAS_DATA_DIR".to_string())?;
        PathBuf::from(home)
            .join(".local")
            .join("share")
            .join("finanzas")
    };

    fs::create_dir_all(&directorio)
        .map_err(|err| format!("no se pudo crear el directorio de datos: {err}"))?;

    Ok(directorio.join("finanzas.db"))
}

fn resolver_puerto(env_archivo: &HashMap<String, String>) -> Result<u16, String> {
    match leer_var("FINANZAS_PORT", env_archivo) {
        Some(val) => val
            .parse::<u16>()
            .map_err(|_| "FINANZAS_PORT debe ser un número de puerto válido".to_string()),
        None => Ok(PUERTO_POR_DEFECTO),
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    let env_archivo = cargar_dotenv_local();

    let ruta_bd = match resolver_ruta_bd(&env_archivo) {
        Ok(r) => r,
        Err(msg) => {
            eprintln!("Error de configuración: {msg}");
            return ExitCode::FAILURE;
        }
    };

    let puerto = match resolver_puerto(&env_archivo) {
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

    let llm_config = llm::ConfigLlm::desde_entorno_con(&env_archivo);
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

    if leer_var("FINANZAS_NO_BROWSER", &env_archivo).as_deref() != Some("1") {
        abrir_navegador(&url);
    }

    if let Err(err) = axum::serve(listener, api::router(almacen, llm_config)).await {
        eprintln!("Error del servidor HTTP: {err}");
        return ExitCode::FAILURE;
    }

    ExitCode::SUCCESS
}

/// Abre la URL local en el navegador por defecto sin crates externos.
fn abrir_navegador(url: &str) {
    #[cfg(target_os = "macos")]
    {
        let _ = Command::new("open").arg(url).spawn();
    }
    #[cfg(target_os = "windows")]
    {
        let _ = Command::new("cmd").args(["/C", "start", "", url]).spawn();
    }
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    {
        let _ = Command::new("xdg-open").arg(url).spawn();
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parsear_dotenv_soporta_bom_export_comillas_y_comentarios_inline() {
        let contenido = "\u{feff}FINANZAS_PORT=3001 # puerto local\n\
export FINANZAS_LLM_MODEL=\"gemini-3.8-flash\"\n\
# comentario\n\
VACIA=\n\
COMILLA_SIMPLE='valor # literal'\n";
        let mapa = parsear_dotenv(contenido);
        assert_eq!(mapa.get("FINANZAS_PORT").map(String::as_str), Some("3001"));
        assert_eq!(
            mapa.get("FINANZAS_LLM_MODEL").map(String::as_str),
            Some("gemini-3.8-flash")
        );
        assert_eq!(
            mapa.get("COMILLA_SIMPLE").map(String::as_str),
            Some("valor # literal")
        );
        assert!(!mapa.contains_key("VACIA"));
    }
}
