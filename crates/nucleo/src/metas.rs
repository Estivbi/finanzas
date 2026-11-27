//! Cálculo puro de metas de ahorro y proyecciones temporales.
//!
//! Todas las operaciones se ejecutan en céntimos enteros (`Dinero`) con redondeo
//! techo (`ceil`) para no infraestimar nunca ni la aportación mensual necesaria
//! ni los meses restantes. La fecha actual (`hoy`) se inyecta por parámetro para
//! que los cálculos sean 100% deterministas y reproducibles en tests.

use std::collections::BTreeMap;

use chrono::{Datelike, Months, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::modelo::{Dinero, Movimiento, TipoMovimiento};

/// Meta de ahorro definida por el usuario (p. ej. compra de un coche).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Meta {
    pub nombre: String,
    pub objetivo: Dinero,
    pub ahorrado: Dinero,
    pub divisa: String,
    pub fecha_objetivo: NaiveDate,
}

/// Estado actual de progreso respecto a la fecha objetivo y el ritmo de ahorro.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EstadoMeta {
    Completada,
    EnCamino,
    Justo,
    Atrasada,
}

/// Proyección cuantitativa de una meta en una fecha dada.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProyeccionMeta {
    pub restante: Dinero,
    pub meses_restantes: u32,
    pub aportacion_mensual_necesaria: Dinero,
    pub ahorro_mensual_estimado: Dinero,
    pub meses_estimados_al_ritmo_actual: Option<u32>,
    pub fecha_estimada: Option<NaiveDate>,
    pub estado: EstadoMeta,
}

fn div_techo_positiva(numerador: i64, denominador: i64) -> i64 {
    debug_assert!(numerador >= 0 && denominador > 0);
    let num = i128::from(numerador);
    let den = i128::from(denominador);
    ((num + den - 1) / den) as i64
}

fn meses_hasta(hoy: NaiveDate, objetivo: NaiveDate) -> u32 {
    if hoy >= objetivo {
        return 0;
    }
    let diff = (objetivo.year() - hoy.year()) * 12 + (objetivo.month() as i32 - hoy.month() as i32);
    diff.max(1) as u32
}

/// Calcula el ahorro neto mensual medio (en céntimos enteros) de los movimientos
/// en `divisa`, agrupando por `(año, mes)`. Devuelve `Dinero::CERO` si no hay datos.
pub fn ahorro_mensual_medio(movimientos: &[Movimiento], divisa: &str) -> Dinero {
    let mut neto_por_mes: BTreeMap<(i32, u32), i128> = BTreeMap::new();

    for mov in movimientos {
        if mov.tipo == TipoMovimiento::Operativo && mov.divisa.eq_ignore_ascii_case(divisa) {
            let clave = (mov.fecha.year(), mov.fecha.month());
            *neto_por_mes.entry(clave).or_insert(0) += i128::from(mov.importe.centimos());
        }
    }

    if neto_por_mes.is_empty() {
        return Dinero::CERO;
    }

    let suma: i128 = neto_por_mes.values().sum();
    let media = suma / (neto_por_mes.len() as i128);
    Dinero::desde_centimos(i64::try_from(media).unwrap_or(i64::MAX))
}

/// Proyecta una `Meta` a fecha `hoy` dado un ritmo de `ahorro_mensual`.
pub fn proyectar_meta(meta: &Meta, ahorro_mensual: Dinero, hoy: NaiveDate) -> ProyeccionMeta {
    let restante_c = (meta.objetivo.centimos() - meta.ahorrado.centimos()).max(0);
    let restante = Dinero::desde_centimos(restante_c);
    let meses_restantes = meses_hasta(hoy, meta.fecha_objetivo);

    if restante_c == 0 {
        return ProyeccionMeta {
            restante: Dinero::CERO,
            meses_restantes,
            aportacion_mensual_necesaria: Dinero::CERO,
            ahorro_mensual_estimado: ahorro_mensual,
            meses_estimados_al_ritmo_actual: Some(0),
            fecha_estimada: Some(hoy),
            estado: EstadoMeta::Completada,
        };
    }

    let aportacion_necesaria_c = if meses_restantes > 0 {
        div_techo_positiva(restante_c, i64::from(meses_restantes))
    } else {
        restante_c
    };
    let aportacion_mensual_necesaria = Dinero::desde_centimos(aportacion_necesaria_c);

    let (meses_estimados, fecha_estimada) = if ahorro_mensual.centimos() > 0 {
        let meses = div_techo_positiva(restante_c, ahorro_mensual.centimos());
        let meses_u32 = u32::try_from(meses).unwrap_or(u32::MAX);
        let fecha = hoy.checked_add_months(Months::new(meses_u32));
        (Some(meses_u32), fecha)
    } else {
        (None, None)
    };

    let estado = if meses_restantes == 0 || ahorro_mensual.centimos() <= 0 {
        EstadoMeta::Atrasada
    } else if ahorro_mensual.centimos() >= aportacion_necesaria_c {
        EstadoMeta::EnCamino
    } else if i128::from(ahorro_mensual.centimos()) * 100 >= i128::from(aportacion_necesaria_c) * 80
    {
        EstadoMeta::Justo
    } else {
        EstadoMeta::Atrasada
    };

    ProyeccionMeta {
        restante,
        meses_restantes,
        aportacion_mensual_necesaria,
        ahorro_mensual_estimado: ahorro_mensual,
        meses_estimados_al_ritmo_actual: meses_estimados,
        fecha_estimada,
        estado,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modelo::Banco;

    fn fecha(a: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(a, m, d).expect("fecha válida")
    }

    fn meta_coche(ahorrado: i64, fecha_objetivo: NaiveDate) -> Meta {
        Meta {
            nombre: "Coche".to_string(),
            objetivo: Dinero::desde_centimos(1_200_000), // 12.000,00 €
            ahorrado: Dinero::desde_centimos(ahorrado),
            divisa: "EUR".to_string(),
            fecha_objetivo,
        }
    }

    #[test]
    fn proyecta_en_camino_justo_atrasada_y_completada() {
        let hoy = fecha(2026, 1, 31);
        // Faltan 10.000 € en 20 meses -> 500 €/mes necesarios
        let meta = meta_coche(200_000, fecha(2027, 9, 30));

        // 600 €/mes -> en camino, 17 meses (ceil(10000 / 600) = 17)
        let p_ok = proyectar_meta(&meta, Dinero::desde_centimos(60_000), hoy);
        assert_eq!(p_ok.meses_restantes, 20);
        assert_eq!(
            p_ok.aportacion_mensual_necesaria,
            Dinero::desde_centimos(50_000)
        );
        assert_eq!(p_ok.meses_estimados_al_ritmo_actual, Some(17));
        assert_eq!(p_ok.fecha_estimada, Some(fecha(2027, 6, 30)));
        assert_eq!(p_ok.estado, EstadoMeta::EnCamino);

        // 420 €/mes (84% de 500 €) -> justo
        let p_justo = proyectar_meta(&meta, Dinero::desde_centimos(42_000), hoy);
        assert_eq!(p_justo.estado, EstadoMeta::Justo);

        // 300 €/mes (60%) -> atrasada
        let p_atras = proyectar_meta(&meta, Dinero::desde_centimos(30_000), hoy);
        assert_eq!(p_atras.estado, EstadoMeta::Atrasada);

        // Ahorro <= 0 -> atrasada sin fecha estimada
        let p_cero = proyectar_meta(&meta, Dinero::CERO, hoy);
        assert_eq!(p_cero.meses_estimados_al_ritmo_actual, None);
        assert_eq!(p_cero.fecha_estimada, None);
        assert_eq!(p_cero.estado, EstadoMeta::Atrasada);

        // Ya completada
        let meta_hecha = meta_coche(1_300_000, fecha(2027, 9, 30));
        let p_hecha = proyectar_meta(&meta_hecha, Dinero::CERO, hoy);
        assert_eq!(p_hecha.restante, Dinero::CERO);
        assert_eq!(p_hecha.meses_estimados_al_ritmo_actual, Some(0));
        assert_eq!(p_hecha.estado, EstadoMeta::Completada);
    }

    #[test]
    fn fecha_estimada_ajusta_fin_de_mes_en_febrero_bisiesto_y_no_bisiesto() {
        let meta = Meta {
            nombre: "Fondo".to_string(),
            objetivo: Dinero::desde_centimos(50_000),
            ahorrado: Dinero::CERO,
            divisa: "EUR".to_string(),
            fecha_objetivo: fecha(2026, 12, 31),
        };
        // 31 ene 2026 + 1 mes = 28 feb 2026
        let p_2026 = proyectar_meta(&meta, Dinero::desde_centimos(50_000), fecha(2026, 1, 31));
        assert_eq!(p_2026.fecha_estimada, Some(fecha(2026, 2, 28)));

        // 31 ene 2028 (bisiesto) + 1 mes = 29 feb 2028
        let p_2028 = proyectar_meta(&meta, Dinero::desde_centimos(50_000), fecha(2028, 1, 31));
        assert_eq!(p_2028.fecha_estimada, Some(fecha(2028, 2, 29)));
    }

    #[test]
    fn calcula_ahorro_mensual_medio_solo_en_la_divisa_de_la_meta() {
        let movs = vec![
            Movimiento {
                banco: Banco::Bbva,
                cuenta: "Principal".to_string(),
                fecha: fecha(2026, 1, 5),
                importe: Dinero::desde_centimos(200_000),
                comision: Dinero::CERO,
                divisa: "EUR".to_string(),
                concepto: "Nomina".to_string(),
                categoria: None,
                tipo: TipoMovimiento::Operativo,
                huella: "1".to_string(),
            },
            Movimiento {
                banco: Banco::Bbva,
                cuenta: "Principal".to_string(),
                fecha: fecha(2026, 1, 20),
                importe: Dinero::desde_centimos(-140_000),
                comision: Dinero::CERO,
                divisa: "EUR".to_string(),
                concepto: "Gastos".to_string(),
                categoria: None,
                tipo: TipoMovimiento::Operativo,
                huella: "2".to_string(),
            },
            Movimiento {
                banco: Banco::Revolut,
                cuenta: "Current".to_string(),
                fecha: fecha(2026, 2, 5),
                importe: Dinero::desde_centimos(40_000),
                comision: Dinero::CERO,
                divisa: "EUR".to_string(),
                concepto: "Extra".to_string(),
                categoria: None,
                tipo: TipoMovimiento::Operativo,
                huella: "3".to_string(),
            },
            // USD no debe entrar en el cálculo de EUR
            Movimiento {
                banco: Banco::Revolut,
                cuenta: "Current".to_string(),
                fecha: fecha(2026, 2, 10),
                importe: Dinero::desde_centimos(-90_000),
                comision: Dinero::CERO,
                divisa: "USD".to_string(),
                concepto: "Viaje".to_string(),
                categoria: None,
                tipo: TipoMovimiento::Operativo,
                huella: "4".to_string(),
            },
        ];

        // Enero EUR = +600 €, Febrero EUR = +400 € -> media = +500 €
        assert_eq!(
            ahorro_mensual_medio(&movs, "EUR"),
            Dinero::desde_centimos(50_000)
        );
    }
}
