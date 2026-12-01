//! Construcción determinista y anónima del contexto financiero para el asistente IA.
//!
//! Invariante de privacidad y fiabilidad:
//! - Solo incluye cifras ya calculadas por Rust (capacidad mensual, totales por
//!   divisa/categoría, recurrentes agregados, metas y sugerencias).
//! - Nunca incluye extractos crudos, descripciones individuales no recurrentes,
//!   nombres personales ni IBANs.

use std::fmt::Write;

use crate::metas::{Meta, ProyeccionMeta};
use crate::recurrentes::AnalisisRecurrentes;
use crate::resumen::{CapacidadMensual, Resumen};
use crate::sugerencias::Sugerencia;

/// Genera un resumen textual compacto con las cifras exactas calculadas por `nucleo`.
pub fn construir_contexto_financiero(
    resumen: &Resumen,
    capacidad: &[CapacidadMensual],
    recurrentes: &AnalisisRecurrentes,
    metas: &[(Meta, ProyeccionMeta)],
    sugerencias: &[Sugerencia],
) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "DATOS FINANCIEROS AGREGADOS (calculados por código, solo movimientos operativos: {} de {}).",
        resumen.movimientos_operativos, resumen.total_movimientos
    );

    if !capacidad.is_empty() {
        let _ = writeln!(out, "\nCAPACIDAD MENSUAL (¿qué me puedo permitir?):");
        for c in capacidad {
            let _ = writeln!(
                out,
                "- {} (media de {} meses): ingresos={}/mes, gastos_fijos={}/mes, gastos_variables={}/mes, aportacion_metas={}/mes, margen_libre={}/mes",
                c.divisa,
                c.meses_analizados,
                c.ingresos_medios_mensuales,
                c.gastos_fijos_mensuales,
                c.gastos_variables_medios_mensuales,
                c.aportacion_metas_mensual,
                c.margen_libre_mensual
            );
        }
    }

    if !resumen.por_divisa.is_empty() {
        let _ = writeln!(out, "\nRESUMEN OPERATIVO ACUMULADO:");
        for d in &resumen.por_divisa {
            let tasa = d
                .tasa_ahorro_pct
                .map(|p| format!("{p}%"))
                .unwrap_or_else(|| "N/A".to_string());
            let _ = writeln!(
                out,
                "- {}: ingresos={}, gastos={}, neto={}, tasa_ahorro={}, movimientos={}",
                d.divisa, d.ingresos, d.gastos, d.neto, tasa, d.movimientos
            );
        }
    }

    let gastos_cat: Vec<_> = resumen
        .por_categoria
        .iter()
        .filter(|c| c.gastos.centimos() < 0)
        .collect();
    if !gastos_cat.is_empty() {
        let _ = writeln!(out, "\nGASTOS POR CATEGORÍA:");
        for c in gastos_cat {
            let _ = writeln!(
                out,
                "- {} ({}): {} ({} movimientos)",
                c.categoria, c.divisa, c.gastos, c.movimientos
            );
        }
    }

    if !recurrentes.recurrentes.is_empty() {
        let _ = writeln!(out, "\nRECURRENTES MENSUALES DETECTADOS:");
        for (idx, r) in recurrentes.recurrentes.iter().enumerate() {
            let tipo = if r.es_ingreso { "ingreso" } else { "gasto" };
            // Anonimizado: `concepto_normalizado` puede contener nombres o IBANs en
            // transferencias periódicas, por lo que nunca se envía al LLM.
            let _ = writeln!(
                out,
                "- [{}] Recurrente #{} ({}): {}/mes ({}/año, {} ocurrencias)",
                tipo,
                idx + 1,
                r.divisa,
                r.importe_medio,
                r.coste_anual_estimado,
                r.ocurrencias
            );
        }
    }

    if !metas.is_empty() {
        let _ = writeln!(out, "\nMETAS DE AHORRO:");
        for (meta, proy) in metas {
            let meses_est = proy
                .meses_estimados_al_ritmo_actual
                .map(|m| format!("{m} meses"))
                .unwrap_or_else(|| "no alcanzable al ritmo actual".to_string());
            let _ = writeln!(
                out,
                "- '{}' ({}): ahorrado={} / objetivo={}, restante={}, fecha_objetivo={}, aportacion_necesaria={}/mes, ritmo_actual={}, estado={:?}",
                meta.nombre,
                meta.divisa,
                meta.ahorrado,
                meta.objetivo,
                proy.restante,
                meta.fecha_objetivo,
                proy.aportacion_mensual_necesaria,
                meses_est,
                proy.estado
            );
        }
    }

    if !sugerencias.is_empty() {
        let _ = writeln!(out, "\nSUGERENCIAS YA CALCULADAS:");
        for s in sugerencias {
            let _ = writeln!(out, "- {}: {}", s.titulo, s.explicacion);
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;

    use super::*;
    use crate::metas::{ahorro_mensual_medio, proyectar_meta};
    use crate::modelo::{Banco, Dinero, Movimiento, TipoMovimiento};
    use crate::recurrentes::analizar_recurrentes;
    use crate::resumen::{calcular_capacidad_mensual, calcular_resumen};
    use crate::sugerencias::generar_sugerencias;

    #[test]
    fn genera_contexto_agregado_sin_filtrar_conceptos_crudos() {
        let hoy = NaiveDate::from_ymd_opt(2026, 3, 15).expect("hoy");
        let movs = vec![
            Movimiento {
                banco: Banco::Bbva,
                cuenta: "Principal".to_string(),
                fecha: NaiveDate::from_ymd_opt(2026, 1, 5).expect("fecha"),
                importe: Dinero::desde_centimos(200_000),
                comision: Dinero::CERO,
                divisa: "EUR".to_string(),
                concepto: "IBAN ES0000000000000000000000 Nomina Privada".to_string(),
                categoria: Some("Ingresos".to_string()),
                tipo: TipoMovimiento::Operativo,
                huella: "1".to_string(),
            },
            Movimiento {
                banco: Banco::Revolut,
                cuenta: "Current".to_string(),
                fecha: NaiveDate::from_ymd_opt(2026, 1, 12).expect("fecha"),
                importe: Dinero::desde_centimos(-45_000),
                comision: Dinero::CERO,
                divisa: "EUR".to_string(),
                concepto: "Compra Puntual Con Nombre Personal".to_string(),
                categoria: Some("Ocio".to_string()),
                tipo: TipoMovimiento::Operativo,
                huella: "2".to_string(),
            },
            // Recurrente mensual con nombre e IBAN en el concepto: tampoco debe filtrarse
            Movimiento {
                banco: Banco::Bbva,
                cuenta: "Principal".to_string(),
                fecha: NaiveDate::from_ymd_opt(2026, 1, 10).expect("fecha"),
                importe: Dinero::desde_centimos(-75_000),
                comision: Dinero::CERO,
                divisa: "EUR".to_string(),
                concepto: "Transferencia Alquiler Juan Perez ES9900001111222233334444".to_string(),
                categoria: Some("Vivienda".to_string()),
                tipo: TipoMovimiento::Operativo,
                huella: "3".to_string(),
            },
            Movimiento {
                banco: Banco::Bbva,
                cuenta: "Principal".to_string(),
                fecha: NaiveDate::from_ymd_opt(2026, 2, 10).expect("fecha"),
                importe: Dinero::desde_centimos(-75_000),
                comision: Dinero::CERO,
                divisa: "EUR".to_string(),
                concepto: "Transferencia Alquiler Juan Perez ES9900001111222233334444".to_string(),
                categoria: Some("Vivienda".to_string()),
                tipo: TipoMovimiento::Operativo,
                huella: "4".to_string(),
            },
        ];
        let metas = vec![Meta {
            nombre: "Ordenador".to_string(),
            objetivo: Dinero::desde_centimos(180_000),
            ahorrado: Dinero::desde_centimos(30_000),
            divisa: "EUR".to_string(),
            fecha_objetivo: NaiveDate::from_ymd_opt(2026, 12, 1).expect("fecha meta"),
        }];

        let resumen = calcular_resumen(&movs);
        let capacidad = calcular_capacidad_mensual(&movs, &metas, hoy);
        let recurrentes = analizar_recurrentes(&movs);
        let metas_proy: Vec<_> = metas
            .iter()
            .map(|m| {
                let ahorro = ahorro_mensual_medio(&movs, &m.divisa);
                (m.clone(), proyectar_meta(m, ahorro, hoy))
            })
            .collect();
        let sugerencias = generar_sugerencias(&movs, &metas, hoy);

        let ctx = construir_contexto_financiero(
            &resumen,
            &capacidad,
            &recurrentes,
            &metas_proy,
            &sugerencias,
        );

        assert!(ctx.contains("CAPACIDAD MENSUAL"));
        assert!(ctx.contains("Ocio (EUR): -450.00"));
        assert!(ctx.contains("Ordenador"));
        assert!(ctx.contains("Recurrente #1"));
        // Invariante de privacidad: ni movimientos puntuales ni recurrentes filtran nombres o IBANs
        assert!(!ctx.contains("ES0000000000000000000000"));
        assert!(!ctx.contains("Nombre Personal"));
        assert!(!ctx.contains("Juan Perez"));
        assert!(!ctx.contains("ES9900001111222233334444"));
    }
}
