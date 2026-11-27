//! Importador para extractos de BBVA en formato `.csv` o `.xlsx`.
//!
//! Detecta automáticamente el formato por cabecera binaria (`PK\x03\x04` para
//! Excel `.xlsx`, resto como CSV). En ambos formatos salta líneas previas de
//! metadatos hasta localizar la cabecera real y conserva el número de línea
//! físico del archivo para `ErrorFila::fila`.

use std::io::{Cursor, Read};

use calamine::{Data, DataType, Reader, Xlsx};
use chrono::{Duration, NaiveDate};

use crate::importadores::{Importador, ResultadoImportacion, asignar_huellas};
use crate::modelo::{Banco, Dinero, ErrorFila, Movimiento};

const COL_FECHA: &[&str] = &["Fecha", "F.Valor", "Fecha contable"];
const COL_CONCEPTO: &[&str] = &["Concepto", "Descripción", "Descripcion"];
const COL_IMPORTE: &[&str] = &["Importe"];
const COL_DIVISA: &[&str] = &["Divisa", "Moneda"];
const COL_CUENTA_OPCIONAL: &str = "Cuenta";

const CUENTA_POR_DEFECTO: &str = "Principal";
const DIVISA_POR_DEFECTO: &str = "EUR";
const MAGIC_XLSX: &[u8] = b"PK\x03\x04";

/// Parser para archivos CSV y Excel (`.xlsx`) exportados desde BBVA.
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
    divisa: Option<usize>,
    cuenta: Option<usize>,
}

fn coincide_columna(celda: &str, candidatas: &[&str]) -> bool {
    let limpia = celda.trim_start_matches('\u{feff}').trim();
    candidatas.iter().any(|c| c.eq_ignore_ascii_case(limpia))
}

/// Localiza la primera línea CSV que contiene las columnas obligatorias de BBVA.
fn localizar_cabecera_csv(contenido: &str) -> Option<CabeceraLocalizada> {
    let mut offset = 0;

    for (idx, linea) in contenido.split_inclusive('\n').enumerate() {
        let sin_bom = linea.trim_start_matches('\u{feff}').trim();
        if !sin_bom.is_empty() {
            let delimitador = if sin_bom.contains(';') { b';' } else { b',' };
            let sep = delimitador as char;
            let columnas: Vec<&str> = sin_bom.split(sep).map(str::trim).collect();

            let tiene_fecha = columnas.iter().any(|c| coincide_columna(c, COL_FECHA));
            let tiene_concepto = columnas.iter().any(|c| coincide_columna(c, COL_CONCEPTO));
            let tiene_importe = columnas.iter().any(|c| coincide_columna(c, COL_IMPORTE));

            if tiene_fecha && tiene_concepto && tiene_importe {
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
    fn desde_slice(cabeceras: &[String], fila_cabecera: usize) -> Result<Self, ErrorFila> {
        let buscar = |candidatas: &'static [&'static str]| -> Result<usize, ErrorFila> {
            cabeceras
                .iter()
                .position(|c| coincide_columna(c, candidatas))
                .ok_or_else(|| ErrorFila {
                    fila: fila_cabecera,
                    columna: candidatas[0],
                    motivo: "columna obligatoria ausente en la cabecera".to_string(),
                })
        };

        let divisa = cabeceras
            .iter()
            .position(|c| coincide_columna(c, COL_DIVISA));
        let cuenta = cabeceras
            .iter()
            .position(|c| c.trim().eq_ignore_ascii_case(COL_CUENTA_OPCIONAL));

        Ok(Self {
            fecha: buscar(COL_FECHA)?,
            concepto: buscar(COL_CONCEPTO)?,
            importe: buscar(COL_IMPORTE)?,
            divisa,
            cuenta,
        })
    }
}

fn parsear_fecha_texto(texto: &str) -> Result<NaiveDate, &'static str> {
    let limpio = texto.trim();
    if let Ok(f) = NaiveDate::parse_from_str(limpio, "%d/%m/%Y") {
        return Ok(f);
    }
    if let Ok(f) = NaiveDate::parse_from_str(limpio, "%Y-%m-%d") {
        return Ok(f);
    }
    Err("formato de fecha inválido (esperado dd/mm/aaaa)")
}

fn parsear_fecha_celda(celda: &Data) -> Result<NaiveDate, &'static str> {
    if let Some(fecha) = celda.as_date() {
        return Ok(fecha);
    }
    match celda {
        Data::String(s) => parsear_fecha_texto(s),
        Data::Float(f) if f.is_finite() && *f >= 1.0 => {
            // Número de serie de fecha de Excel (base 1899-12-30).
            let base = NaiveDate::from_ymd_opt(1899, 12, 30).ok_or("fecha base inválida")?;
            base.checked_add_signed(Duration::days(f.trunc() as i64))
                .ok_or("fecha Excel fuera de rango")
        }
        _ => Err("formato de fecha inválido en celda Excel"),
    }
}

fn parsear_importe_celda(celda: &Data) -> Result<Dinero, &'static str> {
    match celda {
        Data::Int(i) => i
            .checked_mul(100)
            .map(Dinero::desde_centimos)
            .ok_or("importe fuera de rango"),
        Data::Float(f) if f.is_finite() => {
            // Excel guarda las celdas numéricas en binario IEEE-754; convertimos
            // en la frontera a texto con 2 decimales y delegamos al parser exacto.
            let texto = format!("{f:.2}");
            Dinero::parsear_decimal(&texto, '.')
        }
        Data::String(s) => Dinero::parsear_europeo(s).or_else(|_| Dinero::parsear_decimal(s, '.')),
        _ => Err("importe inválido en celda Excel"),
    }
}

fn celda_como_texto(celda: &Data) -> String {
    match celda {
        Data::String(s) => s.trim().to_string(),
        Data::Int(i) => i.to_string(),
        Data::Float(f) => f.to_string(),
        _ => String::new(),
    }
}

fn importar_csv(bytes: &[u8]) -> ResultadoImportacion {
    let mut resultado = ResultadoImportacion::default();
    let Ok(contenido) = std::str::from_utf8(bytes) else {
        resultado.errores.push(ErrorFila {
            fila: 1,
            columna: "archivo",
            motivo: "no se pudo leer el archivo como texto UTF-8".to_string(),
        });
        return resultado;
    };

    let Some(cab) = localizar_cabecera_csv(contenido) else {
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

    let cabeceras: Vec<String> = match csv_lector.headers() {
        Ok(c) => c.iter().map(str::to_string).collect(),
        Err(_) => {
            resultado.errores.push(ErrorFila {
                fila: cab.fila_cabecera,
                columna: "cabecera",
                motivo: "no se pudo leer la cabecera CSV".to_string(),
            });
            return resultado;
        }
    };

    let cols = match IndicesColumnas::desde_slice(&cabeceras, cab.fila_cabecera) {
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

        if registro.iter().all(|c| c.trim().is_empty()) {
            resultado.omitidos += 1;
            continue;
        }

        let campo = |idx: usize| registro.get(idx).map(str::trim).unwrap_or("");

        let fecha = match parsear_fecha_texto(campo(cols.fecha)) {
            Ok(f) => f,
            Err(motivo) => {
                resultado.errores.push(ErrorFila {
                    fila,
                    columna: COL_FECHA[0],
                    motivo: motivo.to_string(),
                });
                continue;
            }
        };

        let importe = match Dinero::parsear_europeo(campo(cols.importe)) {
            Ok(d) => d,
            Err(motivo) => {
                resultado.errores.push(ErrorFila {
                    fila,
                    columna: COL_IMPORTE[0],
                    motivo: motivo.to_string(),
                });
                continue;
            }
        };

        let divisa = cols
            .divisa
            .map(campo)
            .filter(|d| !d.is_empty())
            .map(str::to_ascii_uppercase)
            .unwrap_or_else(|| DIVISA_POR_DEFECTO.to_string());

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
            tipo: crate::modelo::TipoMovimiento::Operativo,
            huella: String::new(),
        });
    }

    asignar_huellas(&mut resultado.movimientos);
    resultado
}

fn procesar_filas_xlsx(filas: &[Vec<Data>], fila_inicial: usize) -> ResultadoImportacion {
    let mut resultado = ResultadoImportacion::default();

    let mut cabecera_encontrada: Option<(usize, IndicesColumnas)> = None;
    for (idx, fila) in filas.iter().enumerate() {
        let textos: Vec<String> = fila.iter().map(celda_como_texto).collect();
        if let Ok(indices) = IndicesColumnas::desde_slice(&textos, fila_inicial + idx) {
            cabecera_encontrada = Some((idx, indices));
            break;
        }
    }

    let Some((idx_cab, cols)) = cabecera_encontrada else {
        resultado.errores.push(ErrorFila {
            fila: 1,
            columna: "cabecera",
            motivo: "no se encontró una cabecera válida de BBVA en el Excel".to_string(),
        });
        return resultado;
    };

    for (offset, fila_celdas) in filas[idx_cab + 1..].iter().enumerate() {
        let fila_num = fila_inicial + idx_cab + 1 + offset;

        if fila_celdas.iter().all(DataType::is_empty) {
            resultado.omitidos += 1;
            continue;
        }

        let celda = |idx: usize| fila_celdas.get(idx).unwrap_or(&Data::Empty);

        let fecha = match parsear_fecha_celda(celda(cols.fecha)) {
            Ok(f) => f,
            Err(motivo) => {
                resultado.errores.push(ErrorFila {
                    fila: fila_num,
                    columna: COL_FECHA[0],
                    motivo: motivo.to_string(),
                });
                continue;
            }
        };

        let importe = match parsear_importe_celda(celda(cols.importe)) {
            Ok(d) => d,
            Err(motivo) => {
                resultado.errores.push(ErrorFila {
                    fila: fila_num,
                    columna: COL_IMPORTE[0],
                    motivo: motivo.to_string(),
                });
                continue;
            }
        };

        let divisa = cols
            .divisa
            .map(|i| celda_como_texto(celda(i)))
            .filter(|d| !d.is_empty())
            .map(|d| d.to_ascii_uppercase())
            .unwrap_or_else(|| DIVISA_POR_DEFECTO.to_string());

        let cuenta = cols
            .cuenta
            .map(|i| celda_como_texto(celda(i)))
            .filter(|c| !c.is_empty())
            .unwrap_or_else(|| CUENTA_POR_DEFECTO.to_string());

        let concepto = celda_como_texto(celda(cols.concepto));

        resultado.movimientos.push(Movimiento {
            banco: Banco::Bbva,
            cuenta,
            fecha,
            importe,
            comision: Dinero::CERO,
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

fn importar_xlsx(bytes: &[u8]) -> ResultadoImportacion {
    let mut resultado = ResultadoImportacion::default();
    let mut libro: Xlsx<Cursor<&[u8]>> = match Xlsx::new(Cursor::new(bytes)) {
        Ok(l) => l,
        Err(_) => {
            resultado.errores.push(ErrorFila {
                fila: 1,
                columna: "archivo",
                motivo: "no se pudo abrir el archivo Excel (.xlsx)".to_string(),
            });
            return resultado;
        }
    };

    let Some(hoja) = libro.sheet_names().first().cloned() else {
        resultado.errores.push(ErrorFila {
            fila: 1,
            columna: "archivo",
            motivo: "el archivo Excel no contiene hojas".to_string(),
        });
        return resultado;
    };

    let rango = match libro.worksheet_range(&hoja) {
        Ok(r) => r,
        Err(_) => {
            resultado.errores.push(ErrorFila {
                fila: 1,
                columna: "archivo",
                motivo: "no se pudo leer la hoja del Excel".to_string(),
            });
            return resultado;
        }
    };

    let fila_inicial = rango.start().map(|(r, _)| r as usize + 1).unwrap_or(1);
    let filas: Vec<Vec<Data>> = rango.rows().map(|r| r.to_vec()).collect();
    procesar_filas_xlsx(&filas, fila_inicial)
}

impl Importador for ImportadorBbva {
    fn importar<R: Read>(&self, mut lector: R) -> ResultadoImportacion {
        let mut bytes = Vec::new();
        if lector.read_to_end(&mut bytes).is_err() {
            return ResultadoImportacion {
                errores: vec![ErrorFila {
                    fila: 1,
                    columna: "archivo",
                    motivo: "no se pudo leer el archivo".to_string(),
                }],
                ..Default::default()
            };
        }

        if bytes.starts_with(MAGIC_XLSX) {
            importar_xlsx(&bytes)
        } else {
            importar_csv(&bytes)
        }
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

    #[test]
    fn procesa_filas_xlsx_con_preambulo_y_celdas_numericas() {
        let filas = vec![
            vec![Data::String("Extracto BBVA".to_string())],
            vec![
                Data::String("Fecha".to_string()),
                Data::String("Concepto".to_string()),
                Data::String("Importe".to_string()),
                Data::String("Divisa".to_string()),
            ],
            vec![
                Data::String("15/01/2026".to_string()),
                Data::String("Supermercado Ejemplo".to_string()),
                Data::Float(-45.80),
                Data::String("EUR".to_string()),
            ],
            vec![
                Data::Float(46037.0), // 2026-01-15 en serie Excel
                Data::String("Nomina Sintetica".to_string()),
                Data::Int(2400),
                Data::Empty, // debe asumir EUR
            ],
        ];

        let res = procesar_filas_xlsx(&filas, 1);
        assert!(res.errores.is_empty(), "errores: {:?}", res.errores);
        assert_eq!(res.movimientos.len(), 2);
        assert_eq!(res.movimientos[0].importe, Dinero::desde_centimos(-4_580));
        assert_eq!(res.movimientos[1].importe, Dinero::desde_centimos(240_000));
        assert_eq!(res.movimientos[1].divisa, "EUR");
    }

    #[test]
    fn xlsx_corrupto_devuelve_error_limpio_sin_panico() {
        let corrupto = b"PK\x03\x04no-es-un-xlsx-valido";
        let res = ImportadorBbva.importar(&corrupto[..]);
        assert!(res.movimientos.is_empty());
        assert_eq!(res.errores.len(), 1);
        assert_eq!(res.errores[0].columna, "archivo");
    }
}
