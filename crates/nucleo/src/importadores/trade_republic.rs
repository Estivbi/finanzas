//! Importador CSV para extractos de Trade Republic.
//!
//! Usa una plantilla CSV limpia (`Date,Type,Description,Amount,Currency`) con
//! fechas ISO `YYYY-MM-DD` y punto decimal `.`. Las cabeceras están centralizadas
//! en constantes para adaptarlas rápidamente en cuanto se confirme el formato real.

use std::io::Read;

use chrono::NaiveDate;

use crate::importadores::{Importador, ResultadoImportacion, asignar_huellas};
use crate::modelo::{Banco, Dinero, ErrorFila, Movimiento};

const COL_DATE: &str = "Date";
const COL_DESCRIPTION: &str = "Description";
const COL_AMOUNT: &str = "Amount";
const COL_CURRENCY: &str = "Currency";

const CUENTA_EFECTIVO: &str = "Efectivo";

/// Parser para archivos CSV de Trade Republic.
#[derive(Debug, Default, Clone, Copy)]
pub struct ImportadorTradeRepublic;

struct IndicesColumnas {
    date: usize,
    description: usize,
    amount: usize,
    currency: usize,
}

impl IndicesColumnas {
    fn desde_cabeceras(cabeceras: &csv::StringRecord) -> Result<Self, ErrorFila> {
        let buscar = |nombre: &'static str| -> Result<usize, ErrorFila> {
            cabeceras
                .iter()
                .position(|c| c.trim_start_matches('\u{feff}').trim() == nombre)
                .ok_or_else(|| ErrorFila {
                    fila: 1,
                    columna: nombre,
                    motivo: "columna obligatoria ausente en la cabecera".to_string(),
                })
        };

        Ok(Self {
            date: buscar(COL_DATE)?,
            description: buscar(COL_DESCRIPTION)?,
            amount: buscar(COL_AMOUNT)?,
            currency: buscar(COL_CURRENCY)?,
        })
    }
}

impl Importador for ImportadorTradeRepublic {
    fn importar<R: Read>(&self, lector: R) -> ResultadoImportacion {
        let mut resultado = ResultadoImportacion::default();
        let mut csv_lector = csv::ReaderBuilder::new().flexible(true).from_reader(lector);

        let cabeceras = match csv_lector.headers() {
            Ok(c) => c.clone(),
            Err(_) => {
                resultado.errores.push(ErrorFila {
                    fila: 1,
                    columna: "cabecera",
                    motivo: "no se pudo leer la cabecera CSV".to_string(),
                });
                return resultado;
            }
        };

        let cols = match IndicesColumnas::desde_cabeceras(&cabeceras) {
            Ok(indices) => indices,
            Err(err) => {
                resultado.errores.push(err);
                return resultado;
            }
        };

        for (indice, registro_res) in csv_lector.records().enumerate() {
            let fila = indice + 2;

            let registro = match registro_res {
                Ok(r) => r,
                Err(_) => {
                    resultado.errores.push(ErrorFila {
                        fila,
                        columna: "fila",
                        motivo: "fila CSV malformada".to_string(),
                    });
                    continue;
                }
            };

            if registro.iter().all(|c| c.trim().is_empty()) {
                resultado.omitidos += 1;
                continue;
            }

            let campo = |idx: usize| registro.get(idx).map(str::trim).unwrap_or("");

            let fecha = match NaiveDate::parse_from_str(campo(cols.date), "%Y-%m-%d") {
                Ok(f) => f,
                Err(_) => {
                    resultado.errores.push(ErrorFila {
                        fila,
                        columna: COL_DATE,
                        motivo: "formato de fecha inválido (esperado YYYY-MM-DD)".to_string(),
                    });
                    continue;
                }
            };

            let importe = match Dinero::parsear_decimal(campo(cols.amount), '.') {
                Ok(d) => d,
                Err(motivo) => {
                    resultado.errores.push(ErrorFila {
                        fila,
                        columna: COL_AMOUNT,
                        motivo: motivo.to_string(),
                    });
                    continue;
                }
            };

            let divisa = campo(cols.currency).to_ascii_uppercase();
            if divisa.is_empty() {
                resultado.errores.push(ErrorFila {
                    fila,
                    columna: COL_CURRENCY,
                    motivo: "divisa vacía".to_string(),
                });
                continue;
            }

            let concepto = campo(cols.description).to_string();

            resultado.movimientos.push(Movimiento {
                banco: Banco::TradeRepublic,
                cuenta: CUENTA_EFECTIVO.to_string(),
                fecha,
                importe,
                comision: Dinero::CERO,
                divisa,
                concepto,
                categoria: None,
                huella: String::new(),
            });
        }

        asignar_huellas(&mut resultado.movimientos);
        resultado
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fila_rota_no_aborta_y_no_filtra_datos_sensibles() {
        let csv_datos = "\
Date,Type,Description,Amount,Currency
2026-01-01,Interest,Interes mensual,18.45,EUR
2026-01-02,Card,Concepto Privado,NO_NUM,EUR
fecha-mala,Card,Otro Privado,-5.00,EUR
2026-01-05,Card,Farmacia,-9.50,EUR
";
        let res = ImportadorTradeRepublic.importar(csv_datos.as_bytes());
        assert_eq!(res.movimientos.len(), 2);
        assert_eq!(res.errores.len(), 2);

        assert_eq!(res.errores[0].fila, 3);
        assert_eq!(res.errores[0].columna, "Amount");
        assert!(!res.errores[0].to_string().contains("Concepto Privado"));
        assert!(!res.errores[0].to_string().contains("NO_NUM"));

        assert_eq!(res.errores[1].fila, 4);
        assert_eq!(res.errores[1].columna, "Date");
        assert!(!res.errores[1].to_string().contains("Otro Privado"));
    }

    #[test]
    fn cabecera_incompleta_reporta_columna_faltante() {
        let csv_datos = "Date,Description\n2026-01-01,Prueba\n";
        let res = ImportadorTradeRepublic.importar(csv_datos.as_bytes());
        assert!(res.movimientos.is_empty());
        assert_eq!(res.errores.len(), 1);
        assert_eq!(res.errores[0].fila, 1);
        assert_eq!(res.errores[0].columna, "Amount");
    }
}
