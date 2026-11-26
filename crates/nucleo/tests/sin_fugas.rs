//! Test anti-fuga de datos bancarios.
//!
//! Garantiza la invariante de privacidad del repositorio: ningún archivo con
//! extensiones de extractos bancarios o bases de datos puede vivir en el repo
//! fuera de `fixtures/`, ni pueden existir carpetas `data/` o `datos-reales/`.
//! Usa únicamente `std::fs` para evitar añadir dependencias externas en el hito 0.

use std::fs;
use std::path::{Path, PathBuf};

const DIRECTORIOS_IGNORADOS: &[&str] = &[".git", "target", "fixtures", "node_modules"];
const DIRECTORIOS_PROHIBIDOS: &[&str] = &["data", "datos-reales"];
const EXTENSIONES_PROHIBIDAS: &[&str] = &["db", "sqlite", "sqlite3", "csv", "xlsx", "pdf"];

/// Recorre el árbol del repositorio acumulando rutas relativas que vulneren
/// las reglas de privacidad. Nunca lee el contenido de los archivos.
fn buscar_fugas(raiz: &Path, actual: &Path, hallazgos: &mut Vec<PathBuf>) {
    let entradas = fs::read_dir(actual).expect("no se pudo leer directorio del repositorio");

    for entrada in entradas {
        let entrada = entrada.expect("error al leer entrada de directorio");
        let ruta = entrada.path();
        let Some(nombre) = ruta.file_name().and_then(|n| n.to_str()) else {
            continue;
        };

        if ruta.is_dir() {
            if DIRECTORIOS_IGNORADOS.contains(&nombre) {
                continue;
            }
            if DIRECTORIOS_PROHIBIDOS.contains(&nombre) {
                hallazgos.push(ruta.strip_prefix(raiz).unwrap_or(&ruta).to_path_buf());
                continue;
            }
            buscar_fugas(raiz, &ruta, hallazgos);
        } else if let Some(ext) = ruta.extension().and_then(|e| e.to_str()) {
            let ext_min = ext.to_ascii_lowercase();
            if EXTENSIONES_PROHIBIDAS.contains(&ext_min.as_str()) {
                hallazgos.push(ruta.strip_prefix(raiz).unwrap_or(&ruta).to_path_buf());
            }
        }
    }
}

#[test]
fn no_hay_datos_bancarios_fuera_de_fixtures() {
    let manifiesto = Path::new(env!("CARGO_MANIFEST_DIR"));
    let raiz = manifiesto
        .parent()
        .and_then(Path::parent)
        .expect("crates/nucleo debe vivir dos niveles por debajo de la raíz del workspace");

    let mut hallazgos = Vec::new();
    buscar_fugas(raiz, raiz, &mut hallazgos);

    assert!(
        hallazgos.is_empty(),
        "Se encontraron posibles datos bancarios fuera de `fixtures/`: {hallazgos:?}"
    );
}
