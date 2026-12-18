//! Detección determinista de movimientos recurrentes (suscripciones, recibos, nómina)
//! y separación de gastos fijos frente a variables.
//!
//! Heurística explicable: un concepto en la misma divisa y signo se considera
//! recurrente mensual si aparece al menos 2 veces con intervalos consecutivos de
//! 25 a 35 días (cubre meses de 28/29/30/31 días y desplazamientos de fin de
//! semana bancario) y sus importes no se desvían más de un 10% respecto a la media.

use std::collections::{BTreeMap, HashSet};

use chrono::NaiveDate;
use serde::Serialize;

use crate::importadores::normalizar_concepto;
use crate::modelo::{Dinero, Movimiento, TipoMovimiento};

const MIN_DIAS_MENSUAL: i64 = 25;
const MAX_DIAS_MENSUAL: i64 = 35;

/// Movimiento recurrente mensual detectado.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Recurrente {
    pub concepto_normalizado: String,
    pub divisa: String,
    pub es_ingreso: bool,
    pub importe_medio: Dinero,
    pub ocurrencias: usize,
    pub ultima_fecha: NaiveDate,
    /// Proyección anual simple (`importe_medio * 12`).
    pub coste_anual_estimado: Dinero,
}

/// Desglose de importes recurrentes (fijos) frente a variables por divisa.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TotalesFijoVariable {
    pub divisa: String,
    pub gastos_fijos: Dinero,
    pub gastos_variables: Dinero,
    pub ingresos_recurrentes: Dinero,
}

/// Resultado completo del análisis de recurrentes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AnalisisRecurrentes {
    pub recurrentes: Vec<Recurrente>,
    pub por_divisa: Vec<TotalesFijoVariable>,
}

#[derive(Default)]
struct AcumuladorDivisa {
    gastos_fijos: i64,
    gastos_variables: i64,
    ingresos_recurrentes: i64,
}

fn es_serie_mensual_estable(fechas_e_importes: &[(NaiveDate, i64)]) -> Option<i64> {
    if fechas_e_importes.len() < 2 {
        return None;
    }

    let mut ordenados = fechas_e_importes.to_vec();
    ordenados.sort_by_key(|(fecha, _)| *fecha);

    // Todos los intervalos consecutivos deben caer en la ventana mensual (25..=35 días).
    for par in ordenados.windows(2) {
        let dias = (par[1].0 - par[0].0).num_days();
        if !(MIN_DIAS_MENSUAL..=MAX_DIAS_MENSUAL).contains(&dias) {
            return None;
        }
    }

    let suma: i128 = ordenados.iter().map(|(_, c)| i128::from(*c)).sum();
    let media = suma / (ordenados.len() as i128);
    let media_abs = media.abs();

    // Estabilidad de importe: desviación <= 10% respecto a la media (aritmética entera).
    let estable = ordenados.iter().all(|(_, c)| {
        let desv = (i128::from(*c) - media).abs();
        desv * 10 <= media_abs
    });

    if !estable {
        return None;
    }

    i64::try_from(media).ok()
}

/// Detecta movimientos recurrentes mensuales y separa gastos fijos y variables por divisa.
pub fn analizar_recurrentes(movimientos: &[Movimiento]) -> AnalisisRecurrentes {
    let mut grupos: BTreeMap<(String, String, bool), Vec<(NaiveDate, i64)>> = BTreeMap::new();

    for mov in movimientos {
        if mov.tipo != TipoMovimiento::Operativo {
            continue;
        }
        let concepto_norm = normalizar_concepto(&mov.concepto);
        if concepto_norm.is_empty() {
            continue;
        }
        let es_ingreso = mov.importe.centimos() >= 0;
        grupos
            .entry((concepto_norm, mov.divisa.clone(), es_ingreso))
            .or_default()
            .push((mov.fecha, mov.importe.centimos()));
    }

    let mut recurrentes = Vec::new();
    let mut claves_recurrentes: HashSet<(String, String, bool)> = HashSet::new();

    for ((concepto_norm, divisa, es_ingreso), serie) in grupos {
        if let Some(media) = es_serie_mensual_estable(&serie) {
            let ultima_fecha = serie
                .iter()
                .map(|(f, _)| *f)
                .max()
                .unwrap_or(NaiveDate::MIN);

            claves_recurrentes.insert((concepto_norm.clone(), divisa.clone(), es_ingreso));
            recurrentes.push(Recurrente {
                concepto_normalizado: concepto_norm,
                divisa,
                es_ingreso,
                importe_medio: Dinero::desde_centimos(media),
                ocurrencias: serie.len(),
                ultima_fecha,
                coste_anual_estimado: Dinero::desde_centimos(media.saturating_mul(12)),
            });
        }
    }

    let mut por_divisa_map: BTreeMap<String, AcumuladorDivisa> = BTreeMap::new();
    for mov in movimientos {
        if mov.tipo != TipoMovimiento::Operativo {
            continue;
        }
        let concepto_norm = normalizar_concepto(&mov.concepto);
        let es_ingreso = mov.importe.centimos() >= 0;
        let es_rec = claves_recurrentes.contains(&(concepto_norm, mov.divisa.clone(), es_ingreso));
        let ac = por_divisa_map.entry(mov.divisa.clone()).or_default();

        if es_ingreso {
            if es_rec {
                ac.ingresos_recurrentes = ac
                    .ingresos_recurrentes
                    .saturating_add(mov.importe.centimos());
            }
        } else if es_rec {
            ac.gastos_fijos = ac.gastos_fijos.saturating_add(mov.importe.centimos());
        } else {
            ac.gastos_variables = ac.gastos_variables.saturating_add(mov.importe.centimos());
        }
    }

    let por_divisa = por_divisa_map
        .into_iter()
        .map(|(divisa, ac)| TotalesFijoVariable {
            divisa,
            gastos_fijos: Dinero::desde_centimos(ac.gastos_fijos),
            gastos_variables: Dinero::desde_centimos(ac.gastos_variables),
            ingresos_recurrentes: Dinero::desde_centimos(ac.ingresos_recurrentes),
        })
        .collect();

    AnalisisRecurrentes {
        recurrentes,
        por_divisa,
    }
}

/// Categoría automática de una serie mensual de ingresos.
pub const CATEGORIA_NOMINA: &str = "Nómina";
/// Categoría automática de una serie mensual de cargos.
pub const CATEGORIA_RECIBOS: &str = "Recibos";

/// Identifica una serie: concepto normalizado, divisa y signo (ingreso o gasto).
pub type ClaveRecurrente = (String, String, bool);

/// Conjunto de series detectadas, para consultar movimiento a movimiento sin repetir
/// el análisis completo.
pub fn claves_recurrentes(analisis: &AnalisisRecurrentes) -> HashSet<ClaveRecurrente> {
    analisis
        .recurrentes
        .iter()
        .map(|r| {
            (
                r.concepto_normalizado.clone(),
                r.divisa.clone(),
                r.es_ingreso,
            )
        })
        .collect()
}

/// Categoría que corresponde a un movimiento por pertenecer a una serie mensual
/// estable: `Nómina` si entra dinero, `Recibos` si sale. `None` si no es recurrente.
pub fn categoria_por_recurrencia(
    concepto: &str,
    divisa: &str,
    importe: Dinero,
    claves: &HashSet<ClaveRecurrente>,
) -> Option<&'static str> {
    let es_ingreso = importe.centimos() >= 0;
    let clave = (
        normalizar_concepto(concepto),
        divisa.to_string(),
        es_ingreso,
    );
    claves.contains(&clave).then_some(if es_ingreso {
        CATEGORIA_NOMINA
    } else {
        CATEGORIA_RECIBOS
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modelo::Banco;

    fn mov(fecha: (i32, u32, u32), concepto: &str, centimos: i64) -> Movimiento {
        Movimiento {
            banco: Banco::Bbva,
            cuenta: "Principal".to_string(),
            fecha: NaiveDate::from_ymd_opt(fecha.0, fecha.1, fecha.2).expect("fecha válida"),
            importe: Dinero::desde_centimos(centimos),
            comision: Dinero::CERO,
            divisa: "EUR".to_string(),
            concepto: concepto.to_string(),
            categoria: None,
            tipo: TipoMovimiento::Operativo,
            huella: String::new(),
        }
    }

    #[test]
    fn detecta_recurrentes_en_meses_de_28_29_30_y_31_dias() {
        let datos = vec![
            // Suscripción a fin de mes en año bisiesto (2024: 31 ene -> 29 feb -> 31 mar -> 30 abr)
            mov((2024, 1, 31), "Suscripcion Streaming", -1_299),
            mov((2024, 2, 29), "Suscripcion Streaming", -1_299),
            mov((2024, 3, 31), "Suscripcion Streaming", -1_299),
            mov((2024, 4, 30), "Suscripcion Streaming", -1_299),
            // Recibo de luz en año no bisiesto (2026: 31 ene -> 28 feb -> 31 mar) con variación <= 10%
            mov((2026, 1, 31), "Recibo Luz", -6_000),
            mov((2026, 2, 28), "Recibo Luz", -6_400),
            mov((2026, 3, 31), "Recibo Luz", -5_600),
            // Dos cafés el mismo día NO deben marcarse como recurrentes mensuales
            mov((2026, 1, 15), "Cafeteria Sol", -250),
            mov((2026, 1, 15), "Cafeteria Sol", -250),
        ];

        let analisis = analizar_recurrentes(&datos);
        assert_eq!(analisis.recurrentes.len(), 2);

        let streaming = analisis
            .recurrentes
            .iter()
            .find(|r| r.concepto_normalizado == "suscripcion streaming")
            .expect("streaming detectado");
        assert_eq!(streaming.ocurrencias, 4);
        assert_eq!(streaming.importe_medio, Dinero::desde_centimos(-1_299));
        assert_eq!(
            streaming.coste_anual_estimado,
            Dinero::desde_centimos(-15_588)
        );

        let luz = analisis
            .recurrentes
            .iter()
            .find(|r| r.concepto_normalizado == "recibo luz")
            .expect("luz detectada");
        assert_eq!(luz.ocurrencias, 3);
        assert_eq!(luz.importe_medio, Dinero::desde_centimos(-6_000));

        // Separación fijo vs variable
        let eur = &analisis.por_divisa[0];
        assert_eq!(eur.gastos_variables, Dinero::desde_centimos(-500));
        assert_eq!(
            eur.gastos_fijos,
            Dinero::desde_centimos(-1_299 * 4 - 6_000 - 6_400 - 5_600)
        );
    }

    #[test]
    fn descarta_gasto_mensual_si_el_importe_varia_mas_del_10_por_ciento() {
        let datos = vec![
            mov((2026, 1, 10), "Supermercado Barrio", -4_000),
            mov((2026, 2, 10), "Supermercado Barrio", -9_000),
        ];
        let analisis = analizar_recurrentes(&datos);
        assert!(analisis.recurrentes.is_empty());
        assert_eq!(
            analisis.por_divisa[0].gastos_variables,
            Dinero::desde_centimos(-13_000)
        );
    }

    #[test]
    fn categoria_por_recurrencia_distingue_nomina_recibos_y_lo_puntual() {
        let datos = vec![
            mov((2026, 10, 28), "Pago empresa", 240_000),
            mov((2026, 11, 28), "Pago empresa", 240_000),
            mov((2026, 12, 28), "Pago empresa", 240_000),
            mov((2026, 10, 5), "Cargo gimnasio", -3_000),
            mov((2026, 11, 5), "Cargo gimnasio", -3_000),
            mov((2026, 12, 5), "Cargo gimnasio", -3_000),
            mov((2026, 12, 9), "Cafeteria Sol", -250),
        ];
        let claves = claves_recurrentes(&analizar_recurrentes(&datos));
        let cat = |concepto: &str, centimos: i64| {
            categoria_por_recurrencia(concepto, "EUR", Dinero::desde_centimos(centimos), &claves)
        };

        assert_eq!(cat("Pago empresa", 240_000), Some(CATEGORIA_NOMINA));
        assert_eq!(cat("Cargo gimnasio", -3_000), Some(CATEGORIA_RECIBOS));
        assert_eq!(cat("Cafeteria Sol", -250), None);
        // Mismo concepto pero con signo contrario no es la misma serie.
        assert_eq!(cat("Cargo gimnasio", 3_000), None);
    }
}
