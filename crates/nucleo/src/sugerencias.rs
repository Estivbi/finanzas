//! Motor determinista de sugerencias de ahorro explicables.
//!
//! Todas las cifras se calculan por código en aritmética entera (`Dinero`) y cada
//! sugerencia adjunta su `evidencia` numérica auditable. Si en el futuro se usa
//! un modelo local (Ollama), únicamente redactará sobre estos números ya calculados.

use std::collections::BTreeMap;

use chrono::{Datelike, NaiveDate};
use serde::Serialize;

use crate::metas::{EstadoMeta, Meta, ahorro_mensual_medio, proyectar_meta};
use crate::modelo::{Dinero, Movimiento, TipoMovimiento};
use crate::recurrentes::analizar_recurrentes;
use crate::resumen::SIN_CATEGORIA;

/// Umbral mínimo de desvío porcentual sobre la media previa para emitir alerta.
const UMBRAL_DESVIO_PCT: i128 = 20;
/// Exceso mínimo absoluto en céntimos (10,00) para evitar ruido con importes mínimos.
const UMBRAL_EXCESO_CENTIMOS: i64 = 1_000;
/// Incremento de simulación mensual (+100,00) para metas que ya van en camino.
const SIMULACION_EXTRA_CENTIMOS: i64 = 10_000;

/// Clasificación de cada sugerencia generada por reglas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TipoSugerencia {
    DesvioCategoria,
    RecurrentesAnuales,
    SimulacionMeta,
}

/// Sugerencia de ahorro auditable con sus cifras de respaldo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Sugerencia {
    pub tipo: TipoSugerencia,
    pub titulo: String,
    pub explicacion: String,
    pub divisa: String,
    pub impacto_estimado: Dinero,
    pub evidencia: Vec<String>,
}

/// Genera sugerencias de ahorro explicables a partir de movimientos, metas y fecha actual.
pub fn generar_sugerencias(
    movimientos: &[Movimiento],
    metas: &[Meta],
    hoy: NaiveDate,
) -> Vec<Sugerencia> {
    let mut sugerencias = Vec::new();
    sugerencias.extend(sugerencias_desvio_categorias(movimientos));
    sugerencias.extend(sugerencias_recurrentes_anuales(movimientos));
    sugerencias.extend(sugerencias_metas(movimientos, metas, hoy));
    sugerencias
}

type Mes = (i32, u32);

fn sugerencias_desvio_categorias(movimientos: &[Movimiento]) -> Vec<Sugerencia> {
    // Último mes con movimientos por divisa.
    let mut ultimo_mes_por_divisa: BTreeMap<String, Mes> = BTreeMap::new();
    // Gasto absoluto (positivo en céntimos) agrupado por (divisa, categoria, mes).
    let mut gastos_por_mes: BTreeMap<(String, String, Mes), i64> = BTreeMap::new();

    for mov in movimientos {
        if mov.tipo != TipoMovimiento::Operativo {
            continue;
        }
        let mes = (mov.fecha.year(), mov.fecha.month());
        ultimo_mes_por_divisa
            .entry(mov.divisa.clone())
            .and_modify(|actual| {
                if mes > *actual {
                    *actual = mes;
                }
            })
            .or_insert(mes);

        if mov.importe.centimos() < 0 {
            let cat = mov
                .categoria
                .as_deref()
                .unwrap_or(SIN_CATEGORIA)
                .to_string();
            let gasto_abs = mov.importe.centimos().saturating_neg();
            *gastos_por_mes
                .entry((mov.divisa.clone(), cat, mes))
                .or_insert(0) += gasto_abs;
        }
    }

    // Reagrupar por (divisa, categoria) separando último mes vs meses previos.
    let mut por_cat: BTreeMap<(String, String), Vec<(Mes, i64)>> = BTreeMap::new();
    for ((divisa, cat, mes), total) in gastos_por_mes {
        por_cat.entry((divisa, cat)).or_default().push((mes, total));
    }

    let mut salida = Vec::new();
    for ((divisa, categoria), meses) in por_cat {
        let Some(&ultimo_mes) = ultimo_mes_por_divisa.get(&divisa) else {
            continue;
        };

        let gasto_actual = meses
            .iter()
            .find(|(m, _)| *m == ultimo_mes)
            .map(|(_, g)| *g)
            .unwrap_or(0);
        if gasto_actual == 0 {
            continue;
        }

        let previos: Vec<i64> = meses
            .iter()
            .filter(|(m, _)| *m < ultimo_mes)
            .map(|(_, g)| *g)
            .collect();
        if previos.is_empty() {
            continue;
        }

        let suma_previos: i128 = previos.iter().map(|g| i128::from(*g)).sum();
        let media_previa = (suma_previos / (previos.len() as i128)) as i64;
        if media_previa <= 0 {
            continue;
        }

        let exceso = gasto_actual - media_previa;
        if exceso < UMBRAL_EXCESO_CENTIMOS {
            continue;
        }

        let pct = (i128::from(exceso) * 100) / i128::from(media_previa);
        if pct < UMBRAL_DESVIO_PCT {
            continue;
        }

        let actual_d = Dinero::desde_centimos(gasto_actual);
        let media_d = Dinero::desde_centimos(media_previa);
        let exceso_d = Dinero::desde_centimos(exceso);

        salida.push(Sugerencia {
            tipo: TipoSugerencia::DesvioCategoria,
            titulo: format!("Subida de gasto en {categoria} (+{pct}%)"),
            explicacion: format!(
                "En {:04}-{:02} gastas un {pct}% más que tu media previa en {categoria} ({actual_d} {divisa} frente a {media_d} {divisa}).",
                ultimo_mes.0, ultimo_mes.1
            ),
            divisa: divisa.clone(),
            impacto_estimado: exceso_d,
            evidencia: vec![
                format!("Mes {:04}-{:02}: {actual_d} {divisa}", ultimo_mes.0, ultimo_mes.1),
                format!("Media previa ({} meses): {media_d} {divisa}", previos.len()),
                format!("Exceso estimado: {exceso_d} {divisa} (+{pct}%)"),
            ],
        });
    }

    salida
}

fn sugerencias_recurrentes_anuales(movimientos: &[Movimiento]) -> Vec<Sugerencia> {
    let analisis = analizar_recurrentes(movimientos);
    let mut por_divisa: BTreeMap<String, Vec<(&str, i64, i64)>> = BTreeMap::new();

    for rec in &analisis.recurrentes {
        if !rec.es_ingreso {
            por_divisa.entry(rec.divisa.clone()).or_default().push((
                rec.concepto_normalizado.as_str(),
                rec.importe_medio.centimos().saturating_neg(),
                rec.coste_anual_estimado.centimos().saturating_neg(),
            ));
        }
    }

    let mut salida = Vec::new();
    for (divisa, items) in por_divisa {
        let total_anual: i64 = items.iter().map(|(_, _, anual)| *anual).sum();
        if total_anual <= 0 {
            continue;
        }
        let total_d = Dinero::desde_centimos(total_anual);
        let evidencia = items
            .iter()
            .map(|(nombre, mensual, anual)| {
                format!(
                    "{nombre}: {} {divisa}/mes ({} {divisa}/año)",
                    Dinero::desde_centimos(*mensual),
                    Dinero::desde_centimos(*anual)
                )
            })
            .collect();

        salida.push(Sugerencia {
            tipo: TipoSugerencia::RecurrentesAnuales,
            titulo: format!("{} gastos recurrentes detectados ({divisa})", items.len()),
            explicacion: format!(
                "Estos {} gastos recurrentes suman aproximadamente {total_d} {divisa}/año. Revisar suscripciones o tarifas puede liberar ahorro fijo cada mes.",
                items.len()
            ),
            divisa,
            impacto_estimado: total_d,
            evidencia,
        });
    }

    salida
}

fn sugerencias_metas(
    movimientos: &[Movimiento],
    metas: &[Meta],
    hoy: NaiveDate,
) -> Vec<Sugerencia> {
    let mut salida = Vec::new();

    for meta in metas {
        let ahorro_actual = ahorro_mensual_medio(movimientos, &meta.divisa);
        let proy = proyectar_meta(meta, ahorro_actual, hoy);

        if proy.estado == EstadoMeta::Completada {
            continue;
        }

        let divisa = &meta.divisa;
        match proy.estado {
            EstadoMeta::EnCamino => {
                let ahorro_simulado = Dinero::desde_centimos(
                    ahorro_actual
                        .centimos()
                        .saturating_add(SIMULACION_EXTRA_CENTIMOS),
                );
                let proy_sim = proyectar_meta(meta, ahorro_simulado, hoy);
                let meses_actual = proy.meses_estimados_al_ritmo_actual.unwrap_or(0);
                let meses_sim = proy_sim.meses_estimados_al_ritmo_actual.unwrap_or(0);
                let adelanto = meses_actual.saturating_sub(meses_sim);

                salida.push(Sugerencia {
                    tipo: TipoSugerencia::SimulacionMeta,
                    titulo: format!("Meta '{}' en camino", meta.nombre),
                    explicacion: format!(
                        "A tu ritmo actual ({ahorro_actual} {divisa}/mes) llegas en {meses_actual} meses. Si ahorras {ahorro_simulado} {divisa}/mes llegarías en {meses_sim} meses ({adelanto} meses antes)."
                    ),
                    divisa: divisa.clone(),
                    impacto_estimado: Dinero::desde_centimos(SIMULACION_EXTRA_CENTIMOS),
                    evidencia: vec![
                        format!("Restante: {} {divisa}", proy.restante),
                        format!("Ritmo actual: {ahorro_actual} {divisa}/mes ({meses_actual} meses)"),
                        format!("Simulación (+100.00 {divisa}/mes): {meses_sim} meses"),
                    ],
                });
            }
            EstadoMeta::Justo | EstadoMeta::Atrasada => {
                let necesaria = proy.aportacion_mensual_necesaria;
                let brecha = Dinero::desde_centimos(
                    (necesaria.centimos() - ahorro_actual.centimos()).max(0),
                );
                let proy_obj = proyectar_meta(meta, necesaria, hoy);
                let meses_obj = proy_obj.meses_estimados_al_ritmo_actual.unwrap_or(0);

                salida.push(Sugerencia {
                    tipo: TipoSugerencia::SimulacionMeta,
                    titulo: format!("Ajuste necesario para la meta '{}'", meta.nombre),
                    explicacion: format!(
                        "Para llegar a '{}' antes de {}, necesitas ahorrar {necesaria} {divisa}/mes (llegarías en {meses_obj} meses). Te faltan {brecha} {divisa}/mes respecto a tu ahorro medio actual ({ahorro_actual} {divisa}/mes).",
                        meta.nombre, meta.fecha_objetivo
                    ),
                    divisa: divisa.clone(),
                    impacto_estimado: brecha,
                    evidencia: vec![
                        format!("Restante: {} {divisa}", proy.restante),
                        format!("Aportación necesaria: {necesaria} {divisa}/mes"),
                        format!("Ahorro medio actual: {ahorro_actual} {divisa}/mes"),
                    ],
                });
            }
            EstadoMeta::Completada => {}
        }
    }

    salida
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modelo::Banco;

    fn fecha(a: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(a, m, d).expect("fecha válida")
    }

    fn mov(fecha: NaiveDate, concepto: &str, categoria: Option<&str>, centimos: i64) -> Movimiento {
        Movimiento {
            banco: Banco::Bbva,
            cuenta: "Principal".to_string(),
            fecha,
            importe: Dinero::desde_centimos(centimos),
            comision: Dinero::CERO,
            divisa: "EUR".to_string(),
            concepto: concepto.to_string(),
            categoria: categoria.map(str::to_string),
            tipo: TipoMovimiento::Operativo,
            huella: String::new(),
        }
    }

    #[test]
    fn genera_sugerencias_de_desvio_recurrentes_y_meta() {
        let movs = vec![
            // Nómina y gastos previos (ene y feb)
            mov(fecha(2026, 1, 2), "Nomina", Some("Ingresos"), 200_000),
            mov(
                fecha(2026, 1, 10),
                "Restaurante A",
                Some("Restauración"),
                -10_000,
            ),
            mov(fecha(2026, 1, 15), "Streaming Plus", Some("Ocio"), -1_500),
            mov(fecha(2026, 2, 2), "Nomina", Some("Ingresos"), 200_000),
            mov(
                fecha(2026, 2, 10),
                "Restaurante B",
                Some("Restauración"),
                -10_000,
            ),
            mov(fecha(2026, 2, 15), "Streaming Plus", Some("Ocio"), -1_500),
            // Marzo: Restauración sube un 80% (180 € vs media 100 €)
            mov(fecha(2026, 3, 2), "Nomina", Some("Ingresos"), 200_000),
            mov(
                fecha(2026, 3, 10),
                "Restaurante C",
                Some("Restauración"),
                -18_000,
            ),
            mov(fecha(2026, 3, 15), "Streaming Plus", Some("Ocio"), -1_500),
        ];

        let metas = vec![
            Meta {
                nombre: "Coche".to_string(),
                objetivo: Dinero::desde_centimos(1_200_000),
                ahorrado: Dinero::desde_centimos(200_000),
                divisa: "EUR".to_string(),
                fecha_objetivo: fecha(2027, 11, 1),
            },
            // Ya completada: no debe generar sugerencia
            Meta {
                nombre: "Colchon".to_string(),
                objetivo: Dinero::desde_centimos(100_000),
                ahorrado: Dinero::desde_centimos(100_000),
                divisa: "EUR".to_string(),
                fecha_objetivo: fecha(2026, 6, 1),
            },
        ];

        let sugerencias = generar_sugerencias(&movs, &metas, fecha(2026, 3, 20));

        let desvio = sugerencias
            .iter()
            .find(|s| s.tipo == TipoSugerencia::DesvioCategoria)
            .expect("sugerencia de desvío");
        assert!(desvio.titulo.contains("+80%"));
        assert_eq!(desvio.impacto_estimado, Dinero::desde_centimos(8_000));
        assert_eq!(desvio.evidencia.len(), 3);

        let rec = sugerencias
            .iter()
            .find(|s| s.tipo == TipoSugerencia::RecurrentesAnuales)
            .expect("sugerencia de recurrentes");
        assert_eq!(rec.impacto_estimado, Dinero::desde_centimos(18_000)); // 15 € * 12

        let metas_sug: Vec<_> = sugerencias
            .iter()
            .filter(|s| s.tipo == TipoSugerencia::SimulacionMeta)
            .collect();
        assert_eq!(metas_sug.len(), 1);
        assert!(metas_sug[0].titulo.contains("Coche"));
    }

    #[test]
    fn sin_datos_devuelve_lista_vacia() {
        assert!(generar_sugerencias(&[], &[], fecha(2026, 3, 1)).is_empty());
    }
}
