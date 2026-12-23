//! Importadores bancarios y deduplicación idempotente.
//!
//! Todos los bancos implementan el trait `Importador` y devuelven un
//! `ResultadoImportacion` tolerante a fallos: una fila corrupta se registra
//! en `errores` sin abortar el resto del archivo.

pub mod bbva;
pub mod generico;
pub mod revolut;
pub mod trade_republic;

use std::collections::{HashMap, HashSet};
use std::io::Read;

use crate::modelo::{ErrorFila, Movimiento};

/// Resultado de importar un extracto bancario.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct ResultadoImportacion {
    pub movimientos: Vec<Movimiento>,
    pub errores: Vec<ErrorFila>,
    /// Filas válidas ignoradas de forma intencionada (p. ej. estados `PENDING` o `REVERTED`).
    pub omitidos: usize,
}

/// Contrato común para los parsers de cada banco.
pub trait Importador {
    fn importar<R: Read>(&self, lector: R) -> ResultadoImportacion;
}

/// Normaliza un concepto para la huella: elimina espacios redundantes y pasa a minúsculas.
pub fn normalizar_concepto(texto: &str) -> String {
    texto
        .split_whitespace()
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join(" ")
}

/// Calcula y asigna huellas deterministas a un lote de movimientos.
///
/// Incluye un contador de ocurrencia (`1, 2, ...`) dentro del lote para que dos
/// movimientos legítimamente idénticos el mismo día (p. ej. dos cafés iguales)
/// obtengan huellas distintas y no se pierda el segundo, mientras que reimportar
/// el mismo extracto reproduce exactamente las mismas huellas.
pub fn asignar_huellas(movimientos: &mut [Movimiento]) {
    let mut contadores: HashMap<String, u32> = HashMap::new();

    for mov in movimientos {
        let base = format!(
            "{}|{}|{}|{}|{}|{}",
            mov.banco.codigo(),
            mov.cuenta.trim().to_ascii_lowercase(),
            mov.fecha.format("%Y-%m-%d"),
            mov.importe.centimos(),
            mov.divisa,
            normalizar_concepto(&mov.concepto),
        );
        let ocurrencia = contadores.entry(base.clone()).or_insert(0);
        *ocurrencia += 1;
        mov.huella = format!("{base}|{ocurrencia}");
    }
}

/// Filtra `nuevos` descartando los movimientos cuya huella ya exista en `existentes`
/// (o aparezca repetida en el propio lote). Devuelve `(unicos, duplicados)`.
pub fn deduplicar(
    existentes: &HashSet<String>,
    nuevos: Vec<Movimiento>,
) -> (Vec<Movimiento>, usize) {
    let mut vistos = HashSet::new();
    let mut unicos = Vec::with_capacity(nuevos.len());
    let mut duplicados = 0;

    for mov in nuevos {
        if existentes.contains(&mov.huella) || !vistos.insert(mov.huella.clone()) {
            duplicados += 1;
        } else {
            unicos.push(mov);
        }
    }

    (unicos, duplicados)
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;

    use super::*;
    use crate::modelo::{Banco, Dinero};

    fn mov_ejemplo(concepto: &str, centimos: i64) -> Movimiento {
        Movimiento {
            banco: Banco::Revolut,
            cuenta: "Current".to_string(),
            fecha: NaiveDate::from_ymd_opt(2026, 1, 29).expect("fecha válida"),
            importe: Dinero::desde_centimos(centimos),
            comision: Dinero::CERO,
            divisa: "EUR".to_string(),
            concepto: concepto.to_string(),
            categoria: None,
            tipo: crate::modelo::TipoMovimiento::Operativo,
            huella: String::new(),
        }
    }

    #[test]
    fn normaliza_espacios_y_mayusculas_en_concepto() {
        assert_eq!(
            normalizar_concepto("  Cafetería   SOL \t "),
            "cafetería sol"
        );
    }

    #[test]
    fn dos_movimientos_identicos_mismo_dia_reciben_ocurrencia_distinta() {
        let mut lote = vec![
            mov_ejemplo("Cafeteria Sol", -250),
            mov_ejemplo("  cafeteria   sol ", -250),
        ];
        asignar_huellas(&mut lote);

        assert_ne!(lote[0].huella, lote[1].huella);
        assert!(lote[0].huella.ends_with("|1"));
        assert!(lote[1].huella.ends_with("|2"));
    }

    #[test]
    fn reimportar_mismo_lote_deduplica_todo() {
        let mut primero = vec![
            mov_ejemplo("Cafeteria Sol", -250),
            mov_ejemplo("Cafeteria Sol", -250),
        ];
        asignar_huellas(&mut primero);

        let existentes: HashSet<String> = primero.iter().map(|m| m.huella.clone()).collect();

        let mut segundo = vec![
            mov_ejemplo("Cafeteria Sol", -250),
            mov_ejemplo("Cafeteria Sol", -250),
            mov_ejemplo("Otro Comercio", -500),
        ];
        asignar_huellas(&mut segundo);

        let (unicos, duplicados) = deduplicar(&existentes, segundo);
        assert_eq!(duplicados, 2);
        assert_eq!(unicos.len(), 1);
        assert_eq!(unicos[0].concepto, "Otro Comercio");
    }
}
