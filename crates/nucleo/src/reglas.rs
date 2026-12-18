//! Categorización determinista por reglas editables (comercio/concepto → categoría).
//!
//! Usa coincidencia por subcadena sobre texto normalizado en lugar de regex:
//! evita dependencias extra, errores de sintaxis en reglas de usuario y ambigüedad.
//! En caso de varias coincidencias, gana mayor `prioridad` y, a igualdad, el
//! patrón más largo (más específico).

use serde::{Deserialize, Serialize};

use crate::importadores::normalizar_concepto;
use crate::modelo::{Dinero, Movimiento, TipoMovimiento};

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

/// Patrón de texto que fija el tipo de un movimiento (traspaso, inversión…).
///
/// Va en una tabla editable y no en el código porque cada banco redacta distinto y el
/// usuario debe poder corregirlo sin recompilar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PatronTipo {
    pub patron: String,
    pub tipo: TipoMovimiento,
}

impl PatronTipo {
    pub fn nuevo(patron: &str, tipo: TipoMovimiento) -> Self {
        Self {
            patron: normalizar_concepto(patron),
            tipo,
        }
    }
}

/// Patrones iniciales: solo textos inequívocos. `Incoming/Outgoing transfer` no están:
/// pueden ser un pago a un tercero, y esos casos los resuelve el emparejado de traspasos.
pub fn patrones_tipo_por_defecto() -> Vec<PatronTipo> {
    [
        ("buy trade", TipoMovimiento::Inversion),
        ("sell trade", TipoMovimiento::Inversion),
        ("revolut**", TipoMovimiento::Traspaso),
        ("traspaso", TipoMovimiento::Traspaso),
        ("cambio a ", TipoMovimiento::Traspaso),
    ]
    .into_iter()
    .map(|(patron, tipo)| PatronTipo {
        // Sin `normalizar_concepto`: "cambio a " conserva el espacio final a propósito.
        patron: patron.to_string(),
        tipo,
    })
    .collect()
}

/// Un préstamo se trata distinto según el signo, por eso no está en la tabla de patrones.
const PALABRAS_PRESTAMO: [&str; 3] = ["prestamo", "préstamo", "hipoteca"];

/// Decide el tipo financiero de un movimiento por su concepto y su signo.
///
/// 1. Gana el patrón de `patrones` más largo que aparezca en el concepto.
/// 2. Si no hay patrón y menciona un préstamo o hipoteca: lo que **entra** es
///    `Extraordinario` (no es un ingreso real) y la cuota que **sale** queda `Operativo`
///    (es un gasto fijo real; ocultarla falsearía el margen libre).
/// 3. Si nada aplica, `Operativo`.
pub fn clasificar_tipo(concepto: &str, importe: Dinero, patrones: &[PatronTipo]) -> TipoMovimiento {
    let norm = normalizar_concepto(concepto);

    let por_patron = patrones
        .iter()
        .filter(|p| !p.patron.trim().is_empty() && norm.contains(p.patron.as_str()))
        .max_by_key(|p| p.patron.len());
    if let Some(p) = por_patron {
        return p.tipo;
    }

    if importe.centimos() > 0 && PALABRAS_PRESTAMO.iter().any(|k| norm.contains(k)) {
        return TipoMovimiento::Extraordinario;
    }

    TipoMovimiento::Operativo
}

/// Asigna categoría (cuando aún es `None`) y tipo inicial a cada movimiento.
pub fn aplicar_reglas(
    movimientos: &mut [Movimiento],
    reglas: &[ReglaCategoria],
    patrones: &[PatronTipo],
) {
    for mov in movimientos {
        if mov.categoria.is_none() {
            mov.categoria = categorizar_concepto(&mov.concepto, reglas);
        }
        if mov.tipo == TipoMovimiento::Operativo {
            mov.tipo = clasificar_tipo(&mov.concepto, mov.importe, patrones);
        }
    }
}

/// Reglas iniciales en español para que la herramienta sea útil desde el primer arranque.
pub fn reglas_por_defecto() -> Vec<ReglaCategoria> {
    // Las variantes con tilde son necesarias: la normalización no las unifica porque
    // forma parte de la huella de deduplicación y cambiarla rompería lo ya importado.
    [
        ("nomina", "Ingresos"),
        ("nómina", "Ingresos"),
        ("interes", "Ingresos"),
        ("interés", "Ingresos"),
        ("alquiler", "Vivienda"),
        ("supermercado", "Alimentación"),
        ("cafeteria", "Restauración"),
        ("farmacia", "Salud"),
        ("libreria", "Ocio"),
        ("metro", "Transporte"),
        ("prestamo", PRESTAMO),
        ("préstamo", PRESTAMO),
        ("hipoteca", PRESTAMO),
        ("bizum", TERCEROS),
        ("transferencia", TERCEROS),
        ("incoming transfer", TERCEROS),
        ("outgoing transfer", TERCEROS),
    ]
    .into_iter()
    .map(|(patron, categoria)| ReglaCategoria::nueva(patron, categoria, 0))
    .collect()
}

/// Categoría de las cuotas de préstamo e hipoteca.
pub const PRESTAMO: &str = "Préstamo";
/// Categoría de transferencias y bizums con terceros: visibles aparte para que el
/// usuario decida si cuentan o no como ingreso o gasto real.
pub const TERCEROS: &str = "Transferencias y bizums";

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
                tipo: TipoMovimiento::Operativo,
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
                tipo: TipoMovimiento::Operativo,
                huella: "h2".to_string(),
            },
        ];

        aplicar_reglas(&mut movs, &reglas, &patrones_tipo_por_defecto());
        assert_eq!(movs[0].categoria.as_deref(), Some("Manual"));
        assert_eq!(movs[1].categoria.as_deref(), Some("Alimentación"));
    }

    fn tipo(concepto: &str, centimos: i64) -> TipoMovimiento {
        clasificar_tipo(
            concepto,
            Dinero::desde_centimos(centimos),
            &patrones_tipo_por_defecto(),
        )
    }

    #[test]
    fn clasifica_inversion_traspaso_y_operativo_por_patrones() {
        assert_eq!(
            tipo("Operar Buy trade XX001 EMPRESA", -5_000),
            TipoMovimiento::Inversion
        );
        assert_eq!(
            tipo("Operar Sell trade XX001 EMPRESA", 6_000),
            TipoMovimiento::Inversion
        );
        assert_eq!(
            tipo("Transacción con tarjeta Revolut**1234*", -1_000),
            TipoMovimiento::Traspaso
        );
        assert_eq!(
            tipo("Supermercado Barrio", -4_500),
            TipoMovimiento::Operativo
        );
    }

    #[test]
    fn prestamo_depende_del_signo() {
        // Lo que recibes del préstamo no es un ingreso real…
        assert_eq!(
            tipo("Abono Préstamo Coche", 1_000_000),
            TipoMovimiento::Extraordinario
        );
        // …pero la cuota que pagas sí es un gasto fijo real.
        assert_eq!(
            tipo("Cuota préstamo coche", -25_000),
            TipoMovimiento::Operativo
        );
        assert_eq!(tipo("Recibo hipoteca", -60_000), TipoMovimiento::Operativo);
        assert_eq!(
            tipo("Ingreso hipoteca", 10_000_000),
            TipoMovimiento::Extraordinario
        );
    }

    #[test]
    fn patron_de_usuario_y_el_mas_largo_gana() {
        let patrones = vec![
            PatronTipo::nuevo("devolucion", TipoMovimiento::Extraordinario),
            PatronTipo::nuevo("devolucion compra", TipoMovimiento::Operativo),
        ];
        let d = |c: &str| clasificar_tipo(c, Dinero::desde_centimos(500), &patrones);
        assert_eq!(d("Devolucion Hacienda"), TipoMovimiento::Extraordinario);
        assert_eq!(d("Devolucion compra tienda"), TipoMovimiento::Operativo);
        assert_eq!(
            clasificar_tipo("Buy trade X", Dinero::desde_centimos(-1), &[]),
            TipoMovimiento::Operativo
        );
    }

    #[test]
    fn categorias_por_defecto_cubren_nomina_con_tilde_prestamos_y_terceros() {
        let reglas = reglas_por_defecto();
        let c = |t: &str| categorizar_concepto(t, &reglas);
        assert_eq!(c("Abono de nómina").as_deref(), Some("Ingresos"));
        assert_eq!(c("Cuota préstamo coche").as_deref(), Some("Préstamo"));
        assert_eq!(c("Recibo hipoteca").as_deref(), Some("Préstamo"));
        assert_eq!(
            c("Bizum de Ana").as_deref(),
            Some("Transferencias y bizums")
        );
        assert_eq!(
            c("Transferencia Incoming transfer from Alguien").as_deref(),
            Some("Transferencias y bizums")
        );
        assert_eq!(
            c("Outgoing transfer for Alguien").as_deref(),
            Some("Transferencias y bizums")
        );
    }
}
