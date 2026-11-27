//! Importador CSV para extractos de BBVA.
//!
//! Los CSV de BBVA suelen incluir líneas de metadatos antes de la cabecera real,
//! delimitador `;`, fechas `dd/mm/aaaa` e importes en formato europeo (`-1.050,25`).
//! Al saltar el preámbulo se conserva el número de línea físico real del archivo
//! para que `ErrorFila::fila` apunte exactamente a la línea problemática.

use std::io::Read;

use chrono::NaiveDate;

use crate::importadores::{Importador, ResultadoImportacion, asignar_huellas};
use crate::modelo::{Banco, Dinero, ErrorFila, Movimiento};

const COL_FECHA: &str = "Fecha";
const COL_CONCEPTO: &str = "Concepto";
const COL_IMPORTE: &str = "Importe";
const COL_DIVISA: &str = "Divisa";
const COL_CUENTA_OPCIONAL: &str = "Cuenta";

const CUENTA_POR_DEFECTO: &str = "Principal";

/// Parser para archivos CSV exportados desde BBVA.
#[derive(Debug, Default, Clone, Copy)]
pub struct ImportadorBbva;

struct CabeceraLocalizada {
    desplazamiento_bytes: usize,
    fila_cabecera: usize,
    delimitador: u8,
}

struct IndicesColumnas {
    fecha: usize,
    concepto: usize,
    importe: usize,
    divisa: usize,
    cuenta: Option<usize>,
}

/// Localiza la primera línea que contiene todas las columnas obligatorias de BBVA,
/// devolviendo su offset en bytes, su número de línea 1-based y el delimitador.
fn localizar_cabecera(contenido: &str) -> Option<CabeceraLocalizada> {
    let mut offset = 0;

    for (idx, linea) in contenido.split_inclusive('\n').enumerate() {
        let sin_bom = linea.trim_start_matches('\u{feff}').trim();
        if !sin_bom.is_empty() {
            let delimitador = if sin_bom.contains(';') { b';' } else { b',' };
            let sep = delimitador as char;
            let columnas: Vec<&str> = sin_bom.split(sep).map(str::trim).collect();

            if [COL_FECHA, COL_CONCEPTO, COL_IMPORTE, COL_DIVISA]
                .iter()
                .all(|req| columnas.contains(req))
            {
                return Some(CabeceraLocalizada {
                    desplazamiento_bytes: offset,
                    fila_cabecera: idx + 1,
                    delimitador,
                });
            }
        }
        offset += linea.len();
    }

    None
}

impl IndicesColumnas {
    fn desde_cabeceras(
        cabeceras: &csv::StringRecord,
        fila_cabecera: usize,
    ) -> Result<Self, ErrorFila> {
        let buscar = |nombre: &'static str| -> Result<usize, ErrorFila> {
            cabeceras
                .iter()
                .position(|c| c.trim_start_matches('\u{feff}').trim() == nombre)
                .ok_or_else(|| ErrorFila {
                    fila: fila_cabecera,
                    columna: nombre,
                    motivo: "columna obligatoria ausente en la cabecera".to_string(),
                })
        };

        let cuenta = cabeceras
            .iter()
            .position(|c| c.trim() == COL_CUENTA_OPCIONAL);

        Ok(Self {
            fecha: buscar(COL_FECHA)?,
            concepto: buscar(COL_CONCEPTO)?,
            importe: buscar(COL_IMPORTE)?,
            divisa: buscar(COL_DIVISA)?,
            cuenta,
        })
    }
}

impl Importador for ImportadorBbva {
    fn importar<R: Read>(&self, mut lector: R) -> ResultadoImportacion {
        let mut resultado = ResultadoImportacion::default();
        let mut contenido = String::new();

        if lector.read_to_string(&mut contenido).is_err() {
            resultado.errores.push(ErrorFila {
                fila: 1,
                columna: "archivo",
                motivo: "no se pudo leer el archivo como texto UTF-8".to_string(),
            });
            return resultado;
        }

        let Some(cab) = localizar_cabecera(&contenido) else {
            resultado.errores.push(ErrorFila {
                fila: 1,
                columna: "cabecera",
                motivo: "no se encontró una cabecera válida de BBVA".to_string(),
            });
            return resultado;
        };

        let cuerpo = &contenido.as_bytes()[cab.desplazamiento_bytes..];
        let mut csv_lector = csv::ReaderBuilder::new()
            .delimiter(cab.delimitador)
            .flexible(true)
            .from_reader(cuerpo);

        let cabeceras = match csv_lector.headers() {
            Ok(c) => c.clone(),
            Err(_) => {
                resultado.errores.push(ErrorFila {
                    fila: cab.fila_cabecera,
                    columna: "cabecera",
                    motivo: "no se pudo leer la cabecera CSV".to_string(),
                });
                return resultado;
            }
        };

        let cols = match IndicesColumnas::desde_cabeceras(&cabeceras, cab.fila_cabecera) {
            Ok(indices) => indices,
            Err(err) => {
                resultado.errores.push(err);
                return resultado;
            }
        };

        for (indice, registro_res) in csv_lector.records().enumerate() {
            let fila = cab.fila_cabecera + 1 + indice;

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

            // Ignorar filas totalmente vacías al final del extracto.
            if registro.iter().all(|c| c.trim().is_empty()) {
                resultado.omitidos += 1;
                continue;
            }

            let fecha = match NaiveDate::parse_from_str(campo(cols.fecha), "%d/%m/%Y") {
                Ok(f) => f,
                Err(_) => {
                    resultado.errores.push(ErrorFila {
                        fila,
                        columna: COL_FECHA,
                        motivo: "formato de fecha inválido (esperado dd/mm/aaaa)".to_string(),
                    });
                    continue;
                }
            };

            let importe = match Dinero::parsear_europeo(campo(cols.importe)) {
                Ok(d) => d,
                Err(motivo) => {
                    resultado.errores.push(ErrorFila {
                        fila,
                        columna: COL_IMPORTE,
                        motivo: motivo.to_string(),
                    });
                    continue;
                }
            };

            let divisa = campo(cols.divisa).to_ascii_uppercase();
            if divisa.is_empty() {
                resultado.errores.push(ErrorFila {
                    fila,
                    columna: COL_DIVISA,
                    motivo: "divisa vacía".to_string(),
                });
                continue;
            }

            let cuenta = cols
                .cuenta
                .map(campo)
                .filter(|c| !c.is_empty())
                .unwrap_or(CUENTA_POR_DEFECTO)
                .to_string();

            let concepto = campo(cols.concepto).to_string();

            resultado.movimientos.push(Movimiento {
                banco: Banco::Bbva,
                cuenta,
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
    fn salta_preambulo_y_reporta_numero_de_linea_fisico_en_errores() {
        let csv_datos = "\
Metadato linea 1
Metadato linea 2

Fecha;Concepto;Importe;Divisa
02/01/2026;Nomina Ejemplo;2.400,00;EUR
fecha-rota;Concepto Secreto;-10,00;EUR
05/01/2026;Otro Secreto;IMPORTE_MALO;EUR
08/01/2026;Supermercado;-45,80;EUR
";
        let res = ImportadorBbva.importar(csv_datos.as_bytes());
        assert_eq!(res.movimientos.len(), 2);
        assert_eq!(res.errores.len(), 2);

        // Línea 4 es cabecera, línea 5 es 02/01/2026, línea 6 es fecha-rota, línea 7 es IMPORTE_MALO
        assert_eq!(res.errores[0].fila, 6);
        assert_eq!(res.errores[0].columna, "Fecha");
        assert!(!res.errores[0].to_string().contains("Concepto Secreto"));

        assert_eq!(res.errores[1].fila, 7);
        assert_eq!(res.errores[1].columna, "Importe");
        assert!(!res.errores[1].to_string().contains("Otro Secreto"));
        assert!(!res.errores[1].to_string().contains("IMPORTE_MALO"));
    }

    #[test]
    fn soporta_delimitador_coma_y_cuenta_opcional() {
        let csv_datos = "\
Fecha,Cuenta,Concepto,Importe,Divisa
10/01/2026,Ahorro,Transferencia,\"1.200,50\",eur
";
        let res = ImportadorBbva.importar(csv_datos.as_bytes());
        assert!(res.errores.is_empty());
        assert_eq!(res.movimientos.len(), 1);
        assert_eq!(res.movimientos[0].cuenta, "Ahorro");
        assert_eq!(res.movimientos[0].importe, Dinero::desde_centimos(120_050));
        assert_eq!(res.movimientos[0].divisa, "EUR");
    }

    #[test]
    fn sin_cabecera_valida_reporta_error_sin_panico() {
        let csv_datos = "solo texto suelto\nsin columnas esperadas\n";
        let res = ImportadorBbva.importar(csv_datos.as_bytes());
        assert!(res.movimientos.is_empty());
        assert_eq!(res.errores.len(), 1);
        assert_eq!(res.errores[0].fila, 1);
        assert_eq!(res.errores[0].columna, "cabecera");
    }
}
