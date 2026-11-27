//! Cálculo puro de resúmenes financieros y capacidad mensual libre ("qué me puedo permitir").
//!
//! Solo los movimientos `TipoMovimiento::Operativo` entran en ingresos reales,
//! gastos reales, tasa de ahorro y margen libre. Los traspasos, inversiones y
//! extraordinarios se devuelven en `excluidos` para total transparencia sin
//! distorsionar el flujo mensual.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{Datelike, NaiveDate};
use serde::Serialize;

use crate::metas::{EstadoMeta, Meta, ahorro_mensual_medio, proyectar_meta};
use crate::modelo::{Banco, Dinero, Movimiento, TipoMovimiento};
use crate::recurrentes::analizar_recurrentes;

/// Etiqueta usada cuando un movimiento todavía no tiene categoría asignada.
pub const SIN_CATEGORIA: &str = "Sin categoría";

/// Agregado de ingresos, gastos, saldo neto y tasa de ahorro para una divisa.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ResumenDivisa {
    pub divisa: String,
    pub ingresos: Dinero,
    pub gastos: Dinero,
    pub neto: Dinero,
    /// Porcentaje entero de ahorro (`neto / ingresos * 100`), `None` si no hay ingresos.
    pub tasa_ahorro_pct: Option<i64>,
    pub movimientos: usize,
}

/// Agregado por banco y divisa.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ResumenBanco {
    pub banco: Banco,
    pub divisa: String,
    pub ingresos: Dinero,
    pub gastos: Dinero,
    pub neto: Dinero,
    pub movimientos: usize,
}

/// Agregado por categoría y divisa.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ResumenCategoria {
    pub categoria: String,
    pub divisa: String,
    pub ingresos: Dinero,
    pub gastos: Dinero,
    pub neto: Dinero,
    pub movimientos: usize,
}

/// Resumen de movimientos no operativos excluidos del flujo mensual real.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ResumenExcluidos {
    pub tipo: TipoMovimiento,
    pub divisa: String,
    pub entradas: Dinero,
    pub salidas: Dinero,
    pub neto: Dinero,
    pub movimientos: usize,
}

/// Capacidad mensual libre en céntimos enteros ("¿qué me puedo permitir?").
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CapacidadMensual {
    pub divisa: String,
    pub meses_analizados: usize,
    pub ingresos_medios_mensuales: Dinero,
    pub gastos_fijos_mensuales: Dinero,
    pub gastos_variables_medios_mensuales: Dinero,
    pub aportacion_metas_mensual: Dinero,
    /// `ingresos_medios_mensuales - gastos_fijos_mensuales - aportacion_metas_mensual`.
    pub margen_libre_mensual: Dinero,
}

/// Resumen financiero completo sobre un conjunto de movimientos.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Resumen {
    pub total_movimientos: usize,
    pub movimientos_operativos: usize,
    pub por_divisa: Vec<ResumenDivisa>,
    pub por_banco: Vec<ResumenBanco>,
    pub por_categoria: Vec<ResumenCategoria>,
    pub excluidos: Vec<ResumenExcluidos>,
}

#[derive(Default)]
struct Acumulador {
    ingresos: i64,
    gastos: i64,
    movimientos: usize,
}

impl Acumulador {
    fn acumular(&mut self, importe: Dinero) {
        let c = importe.centimos();
        if c >= 0 {
            self.ingresos = self.ingresos.saturating_add(c);
        } else {
            self.gastos = self.gastos.saturating_add(c);
        }
        self.movimientos += 1;
    }

    fn neto(&self) -> i64 {
        self.ingresos.saturating_add(self.gastos)
    }

    fn tasa_ahorro_pct(&self) -> Option<i64> {
        if self.ingresos <= 0 {
            return None;
        }
        let neto = i128::from(self.neto());
        let ing = i128::from(self.ingresos);
        let ajuste = if neto >= 0 { ing / 2 } else { -(ing / 2) };
        Some(((neto * 100 + ajuste) / ing) as i64)
    }
}

/// Calcula el resumen financiero determinista separando el flujo operativo real
/// de traspasos, inversiones y extraordinarios.
pub fn calcular_resumen(movimientos: &[Movimiento]) -> Resumen {
    let mut por_divisa_map: BTreeMap<String, Acumulador> = BTreeMap::new();
    let mut por_banco_map: BTreeMap<(Banco, String), Acumulador> = BTreeMap::new();
    let mut por_categoria_map: BTreeMap<(String, String), Acumulador> = BTreeMap::new();
    let mut excluidos_map: BTreeMap<(TipoMovimiento, String), Acumulador> = BTreeMap::new();
    let mut operativos = 0usize;

    for mov in movimientos {
        if mov.tipo != TipoMovimiento::Operativo {
            excluidos_map
                .entry((mov.tipo, mov.divisa.clone()))
                .or_default()
                .acumular(mov.importe);
            continue;
        }

        operativos += 1;
        por_divisa_map
            .entry(mov.divisa.clone())
            .or_default()
            .acumular(mov.importe);
        por_banco_map
            .entry((mov.banco, mov.divisa.clone()))
            .or_default()
            .acumular(mov.importe);

        let categoria = mov
            .categoria
            .as_deref()
            .unwrap_or(SIN_CATEGORIA)
            .to_string();
        por_categoria_map
            .entry((categoria, mov.divisa.clone()))
            .or_default()
            .acumular(mov.importe);
    }

    let por_divisa = por_divisa_map
        .into_iter()
        .map(|(divisa, ac)| ResumenDivisa {
            divisa,
            ingresos: Dinero::desde_centimos(ac.ingresos),
            gastos: Dinero::desde_centimos(ac.gastos),
            neto: Dinero::desde_centimos(ac.neto()),
            tasa_ahorro_pct: ac.tasa_ahorro_pct(),
            movimientos: ac.movimientos,
        })
        .collect();

    let por_banco = por_banco_map
        .into_iter()
        .map(|((banco, divisa), ac)| ResumenBanco {
            banco,
            divisa,
            ingresos: Dinero::desde_centimos(ac.ingresos),
            gastos: Dinero::desde_centimos(ac.gastos),
            neto: Dinero::desde_centimos(ac.neto()),
            movimientos: ac.movimientos,
        })
        .collect();

    let por_categoria = por_categoria_map
        .into_iter()
        .map(|((categoria, divisa), ac)| ResumenCategoria {
            categoria,
            divisa,
            ingresos: Dinero::desde_centimos(ac.ingresos),
            gastos: Dinero::desde_centimos(ac.gastos),
            neto: Dinero::desde_centimos(ac.neto()),
            movimientos: ac.movimientos,
        })
        .collect();

    let excluidos = excluidos_map
        .into_iter()
        .map(|((tipo, divisa), ac)| ResumenExcluidos {
            tipo,
            divisa,
            entradas: Dinero::desde_centimos(ac.ingresos),
            salidas: Dinero::desde_centimos(ac.gastos),
            neto: Dinero::desde_centimos(ac.neto()),
            movimientos: ac.movimientos,
        })
        .collect();

    Resumen {
        total_movimientos: movimientos.len(),
        movimientos_operativos: operativos,
        por_divisa,
        por_banco,
        por_categoria,
        excluidos,
    }
}

/// Calcula la capacidad mensual libre por divisa usando solo movimientos `Operativo`.
pub fn calcular_capacidad_mensual(
    movimientos: &[Movimiento],
    metas: &[Meta],
    hoy: NaiveDate,
) -> Vec<CapacidadMensual> {
    let mut meses_por_divisa: BTreeMap<String, BTreeSet<(i32, u32)>> = BTreeMap::new();
    let mut ingresos_por_divisa: BTreeMap<String, i128> = BTreeMap::new();

    for mov in movimientos {
        if mov.tipo != TipoMovimiento::Operativo {
            continue;
        }
        meses_por_divisa
            .entry(mov.divisa.clone())
            .or_default()
            .insert((mov.fecha.year(), mov.fecha.month()));
        if mov.importe.centimos() > 0 {
            *ingresos_por_divisa.entry(mov.divisa.clone()).or_insert(0) +=
                i128::from(mov.importe.centimos());
        }
    }

    let analisis_rec = analizar_recurrentes(movimientos);
    let mut fijos_mensuales: BTreeMap<String, i64> = BTreeMap::new();
    for rec in &analisis_rec.recurrentes {
        if !rec.es_ingreso {
            let abs = rec.importe_medio.centimos().saturating_neg();
            *fijos_mensuales.entry(rec.divisa.clone()).or_insert(0) += abs;
        }
    }

    let mut variables_totales: BTreeMap<String, i128> = BTreeMap::new();
    for d in &analisis_rec.por_divisa {
        variables_totales.insert(
            d.divisa.clone(),
            i128::from(d.gastos_variables.centimos().saturating_neg()),
        );
    }

    let mut metas_mensuales: BTreeMap<String, i64> = BTreeMap::new();
    for meta in metas {
        let ahorro = ahorro_mensual_medio(movimientos, &meta.divisa);
        let proy = proyectar_meta(meta, ahorro, hoy);
        if proy.estado != EstadoMeta::Completada {
            *metas_mensuales.entry(meta.divisa.clone()).or_insert(0) +=
                proy.aportacion_mensual_necesaria.centimos();
        }
    }

    let mut salida = Vec::new();
    for (divisa, meses) in meses_por_divisa {
        let num_meses = meses.len().max(1);
        let ing_total = ingresos_por_divisa.get(&divisa).copied().unwrap_or(0);
        let ing_medio = (ing_total / (num_meses as i128)) as i64;

        let fijos = fijos_mensuales.get(&divisa).copied().unwrap_or(0);
        let var_total = variables_totales.get(&divisa).copied().unwrap_or(0);
        let var_medio = (var_total / (num_meses as i128)) as i64;
        let aport_metas = metas_mensuales.get(&divisa).copied().unwrap_or(0);

        let margen = ing_medio.saturating_sub(fijos).saturating_sub(aport_metas);

        salida.push(CapacidadMensual {
            divisa,
            meses_analizados: num_meses,
            ingresos_medios_mensuales: Dinero::desde_centimos(ing_medio),
            gastos_fijos_mensuales: Dinero::desde_centimos(fijos),
            gastos_variables_medios_mensuales: Dinero::desde_centimos(var_medio),
            aportacion_metas_mensual: Dinero::desde_centimos(aport_metas),
            margen_libre_mensual: Dinero::desde_centimos(margen),
        });
    }

    salida
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mov(
        banco: Banco,
        divisa: &str,
        centimos: i64,
        categoria: Option<&str>,
        tipo: TipoMovimiento,
        mes: u32,
    ) -> Movimiento {
        Movimiento {
            banco,
            cuenta: "Principal".to_string(),
            fecha: NaiveDate::from_ymd_opt(2026, mes, 15).expect("fecha válida"),
            importe: Dinero::desde_centimos(centimos),
            comision: Dinero::CERO,
            divisa: divisa.to_string(),
            concepto: "Prueba".to_string(),
            categoria: categoria.map(str::to_string),
            tipo,
            huella: String::new(),
        }
    }

    #[test]
    fn resumen_vacio_no_falla() {
        let res = calcular_resumen(&[]);
        assert_eq!(res.total_movimientos, 0);
        assert_eq!(res.movimientos_operativos, 0);
        assert!(res.por_divisa.is_empty());
        assert!(res.por_banco.is_empty());
        assert!(res.por_categoria.is_empty());
        assert!(res.excluidos.is_empty());
    }

    #[test]
    fn separa_divisas_categorias_y_excluye_prestamos_traspasos_e_inversiones() {
        let datos = vec![
            mov(
                Banco::Bbva,
                "EUR",
                200_000,
                Some("Ingresos"),
                TipoMovimiento::Operativo,
                1,
            ),
            mov(
                Banco::Bbva,
                "EUR",
                -100_000,
                Some("Vivienda"),
                TipoMovimiento::Operativo,
                1,
            ),
            mov(
                Banco::Revolut,
                "EUR",
                -50_000,
                None,
                TipoMovimiento::Operativo,
                1,
            ),
            mov(
                Banco::Revolut,
                "USD",
                -1_550,
                Some("Ocio"),
                TipoMovimiento::Operativo,
                1,
            ),
            // No operativos: no deben inflar ingresos reales ni gastos reales
            mov(
                Banco::Bbva,
                "EUR",
                2_250_000,
                None,
                TipoMovimiento::Extraordinario,
                1,
            ),
            mov(
                Banco::Bbva,
                "EUR",
                -2_250_000,
                None,
                TipoMovimiento::Extraordinario,
                1,
            ),
            mov(
                Banco::TradeRepublic,
                "EUR",
                -10_000,
                None,
                TipoMovimiento::Inversion,
                1,
            ),
            mov(
                Banco::Revolut,
                "EUR",
                10_000,
                None,
                TipoMovimiento::Traspaso,
                1,
            ),
        ];

        let res = calcular_resumen(&datos);
        assert_eq!(res.total_movimientos, 8);
        assert_eq!(res.movimientos_operativos, 4);
        assert_eq!(res.excluidos.len(), 3);

        let eur = &res.por_divisa[0];
        assert_eq!(eur.divisa, "EUR");
        assert_eq!(eur.ingresos, Dinero::desde_centimos(200_000));
        assert_eq!(eur.gastos, Dinero::desde_centimos(-150_000));
        assert_eq!(eur.neto, Dinero::desde_centimos(50_000));
        assert_eq!(eur.tasa_ahorro_pct, Some(25));
        assert_eq!(eur.movimientos, 3);
    }

    #[test]
    fn calcula_margen_libre_mensual_descontando_fijos_y_metas() {
        let mut datos = vec![
            mov(
                Banco::Bbva,
                "EUR",
                200_000,
                Some("Ingresos"),
                TipoMovimiento::Operativo,
                1,
            ),
            mov(
                Banco::Bbva,
                "EUR",
                200_000,
                Some("Ingresos"),
                TipoMovimiento::Operativo,
                2,
            ),
            mov(
                Banco::Bbva,
                "EUR",
                -80_000,
                Some("Vivienda"),
                TipoMovimiento::Operativo,
                1,
            ),
            mov(
                Banco::Bbva,
                "EUR",
                -80_000,
                Some("Vivienda"),
                TipoMovimiento::Operativo,
                2,
            ),
            mov(
                Banco::Revolut,
                "EUR",
                -30_000,
                Some("Ocio"),
                TipoMovimiento::Operativo,
                1,
            ),
            mov(
                Banco::Revolut,
                "EUR",
                -50_000,
                Some("Ocio"),
                TipoMovimiento::Operativo,
                2,
            ),
        ];
        // Distinguimos conceptos para que Vivienda sea recurrente fijo y Ocio sea variable
        datos[0].concepto = "Nomina".to_string();
        datos[1].concepto = "Nomina".to_string();
        datos[2].concepto = "Alquiler".to_string();
        datos[3].concepto = "Alquiler".to_string();
        datos[4].concepto = "Restaurante A".to_string();
        datos[5].concepto = "Restaurante B".to_string();

        let metas = vec![Meta {
            nombre: "Viaje".to_string(),
            objetivo: Dinero::desde_centimos(400_000),
            ahorrado: Dinero::CERO,
            divisa: "EUR".to_string(),
            fecha_objetivo: NaiveDate::from_ymd_opt(2026, 11, 15).expect("fecha"),
        }];

        // Hoy = 2026-03-15 -> 8 meses restantes -> 4000 € / 8 = 500 €/mes para meta
        // Margen libre = 2000 € ingresos - 800 € fijos - 500 € meta = 700 €/mes
        let caps = calcular_capacidad_mensual(
            &datos,
            &metas,
            NaiveDate::from_ymd_opt(2026, 3, 15).expect("hoy"),
        );
        assert_eq!(caps.len(), 1);
        assert_eq!(caps[0].meses_analizados, 2);
        assert_eq!(
            caps[0].ingresos_medios_mensuales,
            Dinero::desde_centimos(200_000)
        );
        assert_eq!(
            caps[0].gastos_fijos_mensuales,
            Dinero::desde_centimos(80_000)
        );
        assert_eq!(
            caps[0].gastos_variables_medios_mensuales,
            Dinero::desde_centimos(40_000)
        );
        assert_eq!(
            caps[0].aportacion_metas_mensual,
            Dinero::desde_centimos(50_000)
        );
        assert_eq!(caps[0].margen_libre_mensual, Dinero::desde_centimos(70_000));
    }
}
