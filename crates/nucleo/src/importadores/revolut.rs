//! Importador CSV para extractos de Revolut.
//!
//! Resuelve las columnas por nombre de cabecera (en lugar de índice fijo) para
//! resistir cambios menores en el orden de exportación de Revolut. Solo importa
//! movimientos con estado `COMPLETED`; los estados `PENDING` o `REVERTED` se
//! contabilizan en `omitidos` sin generar error.

use std::io::Read;

use chrono::{NaiveDate, NaiveDateTime};

use crate::importadores::{Importador, ResultadoImportacion, asignar_huellas};
use crate::modelo::{Banco, Dinero, ErrorFila, Movimiento};

const COL_PRODUCT: &[&str] = &["Product", "Producto"];
const COL_STARTED_DATE: &[&str] = &["Started Date", "Fecha de inicio"];
const COL_COMPLETED_DATE: &[&str] = &["Completed Date", "Fecha de finalización"];
const COL_DESCRIPTION: &[&str] = &["Description", "Descripción"];
const COL_AMOUNT: &[&str] = &["Amount", "Importe"];
const COL_FEE: &[&str] = &["Fee", "Comisión"];
const COL_CURRENCY: &[&str] = &["Currency", "Divisa"];
const COL_STATE: &[&str] = &["State", "Estado"];

const ESTADOS_COMPLETADOS: &[&str] = &["COMPLETED", "COMPLETADO"];

/// Parser para archivos CSV exportados desde Revolut (cabeceras en inglés o español).
#[derive(Debug, Default, Clone, Copy)]
pub struct ImportadorRevolut;

struct IndicesColumnas {
    product: usize,
    started_date: usize,
    completed_date: usize,
    description: usize,
    amount: usize,
    fee: usize,
    currency: usize,
    state: usize,
}

impl IndicesColumnas {
    fn desde_cabeceras(cabeceras: &csv::StringRecord) -> Result<Self, ErrorFila> {
        let buscar = |nombres: &'static [&'static str]| -> Result<usize, ErrorFila> {
            cabeceras
                .iter()
                .position(|c| {
                    let limpia = c.trim_start_matches('\u{feff}').trim();
                    nombres.contains(&limpia)
                })
                .ok_or_else(|| ErrorFila {
                    fila: 1,
                    columna: nombres[0],
                    motivo: "columna obligatoria ausente en la cabecera".to_string(),
                })
        };

        Ok(Self {
            product: buscar(COL_PRODUCT)?,
            started_date: buscar(COL_STARTED_DATE)?,
            completed_date: buscar(COL_COMPLETED_DATE)?,
            description: buscar(COL_DESCRIPTION)?,
            amount: buscar(COL_AMOUNT)?,
            fee: buscar(COL_FEE)?,
            currency: buscar(COL_CURRENCY)?,
            state: buscar(COL_STATE)?,
        })
    }
}

fn parsear_fecha_revolut(texto: &str) -> Result<NaiveDate, &'static str> {
    let limpio = texto.trim();
    if limpio.is_empty() {
        return Err("fecha vacía");
    }

    if let Ok(dt) = NaiveDateTime::parse_from_str(limpio, "%Y-%m-%d %H:%M:%S") {
        return Ok(dt.date());
    }

    NaiveDate::parse_from_str(limpio, "%Y-%m-%d").map_err(|_| "formato de fecha inválido")
}

impl Importador for ImportadorRevolut {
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
            // La fila 1 es la cabecera; los datos comienzan en la fila 2.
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

            let campo = |idx: usize| registro.get(idx).map(str::trim).unwrap_or("");

            let estado = campo(cols.state);
            if !ESTADOS_COMPLETADOS.contains(&estado) {
                resultado.omitidos += 1;
                continue;
            }

            let fecha_bruta = campo(cols.completed_date);
            let (col_fecha, texto_fecha) = if !fecha_bruta.is_empty() {
                (COL_COMPLETED_DATE[0], fecha_bruta)
            } else {
                (COL_STARTED_DATE[0], campo(cols.started_date))
            };

            let fecha = match parsear_fecha_revolut(texto_fecha) {
                Ok(f) => f,
                Err(motivo) => {
                    resultado.errores.push(ErrorFila {
                        fila,
                        columna: col_fecha,
                        motivo: motivo.to_string(),
                    });
                    continue;
                }
            };

            let importe = match Dinero::parsear_decimal(campo(cols.amount), '.') {
                Ok(d) => d,
                Err(motivo) => {
                    resultado.errores.push(ErrorFila {
                        fila,
                        columna: COL_AMOUNT[0],
                        motivo: motivo.to_string(),
                    });
                    continue;
                }
            };

            let texto_comision = campo(cols.fee);
            let comision = if texto_comision.is_empty() {
                Dinero::CERO
            } else {
                match Dinero::parsear_decimal(texto_comision, '.') {
                    Ok(d) => d,
                    Err(motivo) => {
                        resultado.errores.push(ErrorFila {
                            fila,
                            columna: COL_FEE[0],
                            motivo: motivo.to_string(),
                        });
                        continue;
                    }
                }
            };

            let divisa = campo(cols.currency).to_ascii_uppercase();
            if divisa.is_empty() {
                resultado.errores.push(ErrorFila {
                    fila,
                    columna: COL_CURRENCY[0],
                    motivo: "divisa vacía".to_string(),
                });
                continue;
            }

            let cuenta = campo(cols.product).to_string();
            if cuenta.is_empty() {
                resultado.errores.push(ErrorFila {
                    fila,
                    columna: COL_PRODUCT[0],
                    motivo: "cuenta vacía".to_string(),
                });
                continue;
            }

            let concepto = campo(cols.description).to_string();

            resultado.movimientos.push(Movimiento {
                banco: Banco::Revolut,
                cuenta,
                fecha,
                importe,
                comision,
                divisa,
                concepto,
                categoria: None,
                tipo: crate::modelo::TipoMovimiento::Operativo,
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
    fn fila_rota_no_aborta_importacion_y_no_filtra_datos_sensibles() {
        let csv_datos = "\
Type,Product,Started Date,Completed Date,Description,Amount,Fee,Currency,State,Balance
CARD_PAYMENT,Current,2026-01-29 10:00:00,2026-01-29 10:01:00,Panaderia Norte,-3.20,0.00,EUR,COMPLETED,100.00
CARD_PAYMENT,Current,2026-01-30 10:00:00,2026-01-30 10:01:00,Concepto Secreto,NO_ES_NUMERO,0.00,EUR,COMPLETED,96.80
CARD_PAYMENT,Current,2026-01-31 10:00:00,fecha-mala,Otro Concepto,-5.00,0.00,EUR,COMPLETED,91.80
CARD_PAYMENT,Current,2026-02-01 10:00:00,2026-02-01 10:01:00,Farmacia Sur,-12.40,0.00,EUR,COMPLETED,79.40
";

        let res = ImportadorRevolut.importar(csv_datos.as_bytes());
        assert_eq!(res.movimientos.len(), 2);
        assert_eq!(res.errores.len(), 2);

        assert_eq!(res.errores[0].fila, 3);
        assert_eq!(res.errores[0].columna, "Amount");
        assert!(!res.errores[0].to_string().contains("Concepto Secreto"));
        assert!(!res.errores[0].to_string().contains("NO_ES_NUMERO"));

        assert_eq!(res.errores[1].fila, 4);
        assert_eq!(res.errores[1].columna, "Completed Date");
        assert!(!res.errores[1].to_string().contains("Otro Concepto"));
    }

    #[test]
    fn cabecera_incompleta_reporta_columna_faltante() {
        let csv_datos = "Type,Product,Description\nCARD_PAYMENT,Current,Test\n";
        let res = ImportadorRevolut.importar(csv_datos.as_bytes());

        assert!(res.movimientos.is_empty());
        assert_eq!(res.errores.len(), 1);
        assert_eq!(res.errores[0].fila, 1);
        assert_eq!(res.errores[0].columna, "Started Date");
    }

    #[test]
    fn tolera_reordenacion_de_columnas_y_started_date_como_respaldo() {
        let csv_datos = "\
Currency,State,Amount,Fee,Description,Completed Date,Started Date,Product
eur,COMPLETED,-4.50,0.10,Metro Ciudad,,2026-02-03 08:15:00,Current
";
        let res = ImportadorRevolut.importar(csv_datos.as_bytes());

        assert!(res.errores.is_empty());
        assert_eq!(res.movimientos.len(), 1);
        let mov = &res.movimientos[0];
        assert_eq!(
            mov.fecha,
            NaiveDate::from_ymd_opt(2026, 2, 3).expect("fecha válida")
        );
        assert_eq!(mov.importe, Dinero::desde_centimos(-450));
        assert_eq!(mov.comision, Dinero::desde_centimos(10));
        assert_eq!(mov.divisa, "EUR");
    }

    #[test]
    fn soporta_cabeceras_en_espanol_y_omite_devuelto() {
        let csv_datos = "\
Tipo,Producto,Fecha de inicio,Fecha de finalización,Descripción,Importe,Comisión,Divisa,State,Saldo
Pago con tarjeta,Actual,2026-10-16 14:00:00,2026-10-17 06:00:00,Tienda Sintetica,-16.50,0.00,EUR,COMPLETADO,83.50
Pago con tarjeta,Actual,2026-10-18 10:00:00,,Cargo Devuelto,-1.00,0.00,EUR,DEVUELTO,
Recargas,Actual,2026-10-20 12:00:00,2026-10-20 12:00:01,Recarga Ejemplo,100.00,0.00,EUR,COMPLETADO,183.50
";
        let res = ImportadorRevolut.importar(csv_datos.as_bytes());
        assert!(res.errores.is_empty(), "errores: {:?}", res.errores);
        assert_eq!(res.movimientos.len(), 2);
        assert_eq!(res.omitidos, 1);
        assert_eq!(res.movimientos[0].cuenta, "Actual");
        assert_eq!(res.movimientos[0].importe, Dinero::desde_centimos(-1_650));
        assert_eq!(res.movimientos[1].importe, Dinero::desde_centimos(10_000));
    }
}
