//! Cálculo puro de resúmenes financieros por divisa, banco y categoría.
//!
//! Agrupa siempre por divisa para impedir sumas silenciosas entre monedas
//! distintas (p. ej. EUR y USD) y usa aritmética entera para la tasa de ahorro.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::modelo::{Banco, Dinero, Movimiento};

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

/// Resumen financiero completo sobre un conjunto de movimientos.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Resumen {
    pub total_movimientos: usize,
    pub por_divisa: Vec<ResumenDivisa>,
    pub por_banco: Vec<ResumenBanco>,
    pub por_categoria: Vec<ResumenCategoria>,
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

/// Calcula el resumen financiero determinista (ordenado por divisa, banco y categoría).
pub fn calcular_resumen(movimientos: &[Movimiento]) -> Resumen {
    let mut por_divisa_map: BTreeMap<String, Acumulador> = BTreeMap::new();
    let mut por_banco_map: BTreeMap<(Banco, String), Acumulador> = BTreeMap::new();
    let mut por_categoria_map: BTreeMap<(String, String), Acumulador> = BTreeMap::new();

    for mov in movimientos {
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

    Resumen {
        total_movimientos: movimientos.len(),
        por_divisa,
        por_banco,
        por_categoria,
    }
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;

    use super::*;

    fn mov(banco: Banco, divisa: &str, centimos: i64, categoria: Option<&str>) -> Movimiento {
        Movimiento {
            banco,
            cuenta: "Principal".to_string(),
            fecha: NaiveDate::from_ymd_opt(2026, 1, 15).expect("fecha válida"),
            importe: Dinero::desde_centimos(centimos),
            comision: Dinero::CERO,
            divisa: divisa.to_string(),
            concepto: "Prueba".to_string(),
            categoria: categoria.map(str::to_string),
            huella: String::new(),
        }
    }

    #[test]
    fn resumen_vacio_no_falla() {
        let res = calcular_resumen(&[]);
        assert_eq!(res.total_movimientos, 0);
        assert!(res.por_divisa.is_empty());
        assert!(res.por_banco.is_empty());
        assert!(res.por_categoria.is_empty());
    }

    #[test]
    fn separa_divisas_categorias_y_calcula_tasa_de_ahorro_entera() {
        let datos = vec![
            mov(Banco::Bbva, "EUR", 200_000, Some("Ingresos")),
            mov(Banco::Bbva, "EUR", -100_000, Some("Vivienda")),
            mov(Banco::Revolut, "EUR", -50_000, None),
            mov(Banco::Revolut, "USD", -1_550, Some("Ocio")),
        ];

        let res = calcular_resumen(&datos);
        assert_eq!(res.total_movimientos, 4);
        assert_eq!(res.por_divisa.len(), 2);

        let eur = &res.por_divisa[0];
        assert_eq!(eur.divisa, "EUR");
        assert_eq!(eur.ingresos, Dinero::desde_centimos(200_000));
        assert_eq!(eur.gastos, Dinero::desde_centimos(-150_000));
        assert_eq!(eur.neto, Dinero::desde_centimos(50_000));
        assert_eq!(eur.tasa_ahorro_pct, Some(25));
        assert_eq!(eur.movimientos, 3);

        let usd = &res.por_divisa[1];
        assert_eq!(usd.divisa, "USD");
        assert_eq!(usd.tasa_ahorro_pct, None);

        assert_eq!(res.por_banco.len(), 3);
        assert_eq!(res.por_categoria.len(), 4);
        assert!(
            res.por_categoria.iter().any(
                |c| c.categoria == SIN_CATEGORIA && c.gastos == Dinero::desde_centimos(-50_000)
            )
        );
    }
}
