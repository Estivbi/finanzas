//! Categorización determinista por reglas editables (comercio/concepto → categoría).
//!
//! Usa coincidencia por subcadena sobre texto normalizado en lugar de regex:
//! evita dependencias extra, errores de sintaxis en reglas de usuario y ambigüedad.
//! En caso de varias coincidencias, gana mayor `prioridad` y, a igualdad, el
//! patrón más largo (más específico).

use serde::{Deserialize, Serialize};

use crate::importadores::normalizar_concepto;
use crate::modelo::Movimiento;

/// Prioridad asignada a reglas generadas automáticamente por corrección manual.
pub const PRIORIDAD_CORRECCION_MANUAL: i32 = 100;
/// Prioridad por defecto para reglas creadas por el usuario.
pub const PRIORIDAD_USUARIO: i32 = 10;

/// Regla de mapeo de un patrón de concepto hacia una categoría.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReglaCategoria {
    pub patron: String,
    pub categoria: String,
    pub prioridad: i32,
}

impl ReglaCategoria {
    pub fn nueva(patron: &str, categoria: &str, prioridad: i32) -> Self {
        Self {
            patron: normalizar_concepto(patron),
            categoria: categoria.trim().to_string(),
            prioridad,
        }
    }
}

/// Evalúa `reglas` sobre un `concepto` y devuelve la categoría ganadora si alguna coincide.
pub fn categorizar_concepto(concepto: &str, reglas: &[ReglaCategoria]) -> Option<String> {
    let concepto_norm = normalizar_concepto(concepto);
    if concepto_norm.is_empty() {
        return None;
    }

    reglas
        .iter()
        .filter_map(|regla| {
            let patron_norm = normalizar_concepto(&regla.patron);
            if patron_norm.is_empty() || !concepto_norm.contains(&patron_norm) {
                return None;
            }
            Some((regla.prioridad, patron_norm.len(), regla.categoria.as_str()))
        })
        .max_by_key(|(prioridad, longitud, _)| (*prioridad, *longitud))
        .map(|(_, _, cat)| cat.to_string())
}

/// Asigna categoría a cada movimiento que aún no tenga una (`categoria.is_none()`).
pub fn aplicar_reglas(movimientos: &mut [Movimiento], reglas: &[ReglaCategoria]) {
    for mov in movimientos {
        if mov.categoria.is_none() {
            mov.categoria = categorizar_concepto(&mov.concepto, reglas);
        }
    }
}

/// Reglas iniciales en español para que la herramienta sea útil desde el primer arranque.
pub fn reglas_por_defecto() -> Vec<ReglaCategoria> {
    [
        ("nomina", "Ingresos"),
        ("interes", "Ingresos"),
        ("alquiler", "Vivienda"),
        ("supermercado", "Alimentación"),
        ("cafeteria", "Restauración"),
        ("farmacia", "Salud"),
        ("libreria", "Ocio"),
        ("metro", "Transporte"),
    ]
    .into_iter()
    .map(|(patron, categoria)| ReglaCategoria::nueva(patron, categoria, 0))
    .collect()
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;

    use super::*;
    use crate::modelo::{Banco, Dinero};

    #[test]
    fn categoriza_ignorando_mayusculas_y_espacios() {
        let reglas = reglas_por_defecto();
        assert_eq!(
            categorizar_concepto("  CAFETERIA   SOL ", &reglas).as_deref(),
            Some("Restauración")
        );
        assert_eq!(
            categorizar_concepto("Supermercado Barrio", &reglas).as_deref(),
            Some("Alimentación")
        );
        assert_eq!(categorizar_concepto("Comercio Desconocido", &reglas), None);
    }

    #[test]
    fn prioridad_mayor_y_patron_mas_especifico_ganan() {
        let reglas = vec![
            ReglaCategoria::nueva("cafeteria", "Restauración", 0),
            ReglaCategoria::nueva("cafeteria estacion", "Transporte", 0),
            ReglaCategoria::nueva("cafeteria sol", "Trabajo", PRIORIDAD_CORRECCION_MANUAL),
        ];

        // A igual prioridad, gana el patrón más largo
        assert_eq!(
            categorizar_concepto("Cafeteria Estacion", &reglas).as_deref(),
            Some("Transporte")
        );
        // Mayor prioridad (corrección manual) vence siempre
        assert_eq!(
            categorizar_concepto("Cafeteria Sol", &reglas).as_deref(),
            Some("Trabajo")
        );
    }

    #[test]
    fn aplicar_reglas_respeta_categorias_ya_asignadas() {
        let reglas = reglas_por_defecto();
        let mut movs = vec![
            Movimiento {
                banco: Banco::Revolut,
                cuenta: "Current".to_string(),
                fecha: NaiveDate::from_ymd_opt(2026, 1, 10).expect("fecha"),
                importe: Dinero::desde_centimos(-250),
                comision: Dinero::CERO,
                divisa: "EUR".to_string(),
                concepto: "Cafeteria Sol".to_string(),
                categoria: Some("Manual".to_string()),
                huella: "h1".to_string(),
            },
            Movimiento {
                banco: Banco::Bbva,
                cuenta: "Principal".to_string(),
                fecha: NaiveDate::from_ymd_opt(2026, 1, 10).expect("fecha"),
                importe: Dinero::desde_centimos(-4_500),
                comision: Dinero::CERO,
                divisa: "EUR".to_string(),
                concepto: "Supermercado Barrio".to_string(),
                categoria: None,
                huella: "h2".to_string(),
            },
        ];

        aplicar_reglas(&mut movs, &reglas);
        assert_eq!(movs[0].categoria.as_deref(), Some("Manual"));
        assert_eq!(movs[1].categoria.as_deref(), Some("Alimentación"));
    }
}
