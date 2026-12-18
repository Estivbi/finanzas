//! Detección de traspasos entre cuentas propias emparejando sus dos extremos.
//!
//! Un traspaso (BBVA → Trade Republic, Revolut → BBVA…) se ve en los extractos como
//! dos movimientos independientes: una salida y una entrada. Si se tratan por separado,
//! la entrada infla los ingresos y la salida los gastos. El texto del concepto no es
//! fiable para detectarlos (cada banco lo redacta distinto), pero la **pareja** sí deja
//! huella: mismo importe con signo contrario, en cuentas distintas y a pocos días.
//!
//! Decisión clave: solo se empareja cuando la pareja es **inequívoca**. Si hay varias
//! candidatas posibles no se toca ninguna. Equivocarse marcando un gasto real como
//! traspaso lo oculta de los resúmenes sin avisar; no clasificar solo lo deja pendiente
//! de que el usuario lo corrija.

use std::collections::HashMap;

use chrono::NaiveDate;

use crate::modelo::{Banco, Dinero};

/// Días máximos entre salida y entrada: los bancos contabilizan con fechas de valor
/// distintas y un fin de semana puede retrasar uno de los dos extremos.
pub const VENTANA_DIAS: i64 = 3;

/// Vista mínima de un movimiento para emparejar; evita acoplar este módulo a SQLite.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidato {
    pub id: i64,
    pub banco: Banco,
    pub cuenta: String,
    pub fecha: NaiveDate,
    pub importe: Dinero,
    pub divisa: String,
}

impl Candidato {
    fn compatible_con(&self, otro: &Self) -> bool {
        self.id != otro.id
            && self.importe.centimos() != 0
            && self.divisa.eq_ignore_ascii_case(&otro.divisa)
            && self.importe.centimos().checked_add(otro.importe.centimos()) == Some(0)
            && (self.banco != otro.banco || self.cuenta != otro.cuenta)
            && (self.fecha - otro.fecha).num_days().abs() <= VENTANA_DIAS
    }
}

/// Devuelve los pares `(id_a, id_b)` de movimientos que son los dos extremos de un
/// mismo traspaso. Cada id aparece como mucho en un par.
pub fn emparejar_traspasos(candidatos: &[Candidato]) -> Vec<(i64, i64)> {
    // Agrupar por (divisa, |importe|) evita comparar todos contra todos: un traspaso
    // solo puede emparejar dentro de su grupo, y con miles de movimientos importa.
    let mut grupos: HashMap<(String, i64), Vec<usize>> = HashMap::new();
    for (idx, c) in candidatos.iter().enumerate() {
        // `checked_abs` descarta i64::MIN, que no tiene valor absoluto representable.
        if let Some(abs) = c.importe.centimos().checked_abs() {
            grupos
                .entry((c.divisa.to_ascii_uppercase(), abs))
                .or_default()
                .push(idx);
        }
    }

    let mut pares = Vec::new();
    for indices in grupos.values() {
        // Para cada movimiento, sus parejas posibles dentro del grupo.
        let posibles: Vec<Vec<usize>> = indices
            .iter()
            .map(|&i| {
                indices
                    .iter()
                    .copied()
                    .filter(|&j| candidatos[i].compatible_con(&candidatos[j]))
                    .collect()
            })
            .collect();

        for (pos, &i) in indices.iter().enumerate() {
            let &[j] = posibles[pos].as_slice() else {
                continue;
            };
            // Inequívoco en ambos sentidos: j también tiene a i como única pareja.
            let pos_j = indices.iter().position(|&k| k == j);
            let reciproco = pos_j.is_some_and(|pj| posibles[pj].as_slice() == [i]);
            // Se emite una sola vez, con el índice menor primero.
            if reciproco && i < j {
                pares.push((candidatos[i].id, candidatos[j].id));
            }
        }
    }
    pares.sort_unstable();
    pares
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cand(id: i64, banco: Banco, cuenta: &str, dia: u32, centimos: i64) -> Candidato {
        Candidato {
            id,
            banco,
            cuenta: cuenta.to_string(),
            fecha: NaiveDate::from_ymd_opt(2026, 12, dia).expect("fecha válida"),
            importe: Dinero::desde_centimos(centimos),
            divisa: "EUR".to_string(),
        }
    }

    #[test]
    fn empareja_salida_y_entrada_entre_bancos_dentro_de_la_ventana() {
        let movs = [
            cand(1, Banco::Bbva, "Principal", 10, -50_000),
            cand(2, Banco::TradeRepublic, "Efectivo", 12, 50_000),
        ];
        assert_eq!(emparejar_traspasos(&movs), vec![(1, 2)]);
    }

    #[test]
    fn no_empareja_fuera_de_la_ventana() {
        let movs = [
            cand(1, Banco::Bbva, "Principal", 10, -50_000),
            cand(2, Banco::TradeRepublic, "Efectivo", 14, 50_000),
        ];
        assert!(emparejar_traspasos(&movs).is_empty());
    }

    #[test]
    fn no_empareja_dentro_de_la_misma_cuenta() {
        let movs = [
            cand(1, Banco::Bbva, "Principal", 10, -5_000),
            cand(2, Banco::Bbva, "Principal", 10, 5_000),
        ];
        assert!(emparejar_traspasos(&movs).is_empty());
    }

    #[test]
    fn empareja_entre_dos_cuentas_del_mismo_banco() {
        let movs = [
            cand(1, Banco::Bbva, "Principal", 10, -5_000),
            cand(2, Banco::Bbva, "Ahorro", 10, 5_000),
        ];
        assert_eq!(emparejar_traspasos(&movs), vec![(1, 2)]);
    }

    #[test]
    fn no_empareja_divisas_distintas_ni_importes_cero() {
        let mut usd = cand(2, Banco::Revolut, "USD", 10, 5_000);
        usd.divisa = "USD".to_string();
        let movs = [
            cand(1, Banco::Bbva, "Principal", 10, -5_000),
            usd,
            cand(3, Banco::Bbva, "Principal", 10, 0),
            cand(4, Banco::Revolut, "EUR", 10, 0),
        ];
        assert!(emparejar_traspasos(&movs).is_empty());
    }

    #[test]
    fn si_hay_varias_candidatas_no_clasifica_ninguna() {
        // Dos pagos de 50 € y un ingreso de 50 €: no se sabe cuál es el traspaso.
        let movs = [
            cand(1, Banco::Bbva, "Principal", 10, -5_000),
            cand(2, Banco::Bbva, "Principal", 11, -5_000),
            cand(3, Banco::Revolut, "EUR", 11, 5_000),
        ];
        assert!(emparejar_traspasos(&movs).is_empty());
    }

    #[test]
    fn traspasos_identicos_el_mismo_dia_se_dejan_para_el_usuario() {
        // Límite conocido: dos traspasos iguales el mismo día son indistinguibles.
        let movs = [
            cand(1, Banco::Bbva, "Principal", 10, -5_000),
            cand(2, Banco::Bbva, "Principal", 10, -5_000),
            cand(3, Banco::Revolut, "EUR", 10, 5_000),
            cand(4, Banco::Revolut, "EUR", 10, 5_000),
        ];
        assert!(emparejar_traspasos(&movs).is_empty());
    }

    #[test]
    fn empareja_dos_traspasos_iguales_si_estan_separados_en_el_tiempo() {
        let movs = [
            cand(1, Banco::Bbva, "Principal", 2, -20_000),
            cand(2, Banco::Revolut, "EUR", 3, 20_000),
            cand(3, Banco::Bbva, "Principal", 20, -20_000),
            cand(4, Banco::Revolut, "EUR", 21, 20_000),
        ];
        let mut pares = emparejar_traspasos(&movs);
        pares.sort_unstable();
        assert_eq!(pares, vec![(1, 2), (3, 4)]);
    }

    #[test]
    fn importe_extremo_no_desborda() {
        let movs = [
            cand(1, Banco::Bbva, "Principal", 10, i64::MIN),
            cand(2, Banco::Revolut, "EUR", 10, i64::MAX),
        ];
        assert!(emparejar_traspasos(&movs).is_empty());
    }
}
