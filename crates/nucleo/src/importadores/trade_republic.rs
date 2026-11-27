//! Importador para extractos de Trade Republic en formato `.csv` o `.pdf`.
//!
//! Detecta automáticamente el formato por cabecera binaria (`%PDF-` para extractos
//! PDF de Trade Republic, resto como CSV). La extracción de texto PDF corre
//! íntegramente en Rust puro sin depender de binarios externos.

use std::io::Read;

use chrono::NaiveDate;

use crate::importadores::{Importador, ResultadoImportacion, asignar_huellas};
use crate::modelo::{Banco, Dinero, ErrorFila, Movimiento};

const COL_DATE: &str = "Date";
const COL_DESCRIPTION: &str = "Description";
const COL_AMOUNT: &str = "Amount";
const COL_CURRENCY: &str = "Currency";

const CUENTA_EFECTIVO: &str = "Efectivo";
const MAGIC_PDF: &[u8] = b"%PDF-";

/// Parser para archivos CSV y extractos PDF de Trade Republic.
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

fn importar_csv(bytes: &[u8]) -> ResultadoImportacion {
    let mut resultado = ResultadoImportacion::default();
    let mut csv_lector = csv::ReaderBuilder::new().flexible(true).from_reader(bytes);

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

fn mes_desde_abreviatura(token: &str) -> Option<u32> {
    let limpio = token.trim_end_matches('.').to_ascii_lowercase();
    match limpio.as_str() {
        "ene" | "jan" => Some(1),
        "feb" => Some(2),
        "mar" => Some(3),
        "abr" | "apr" => Some(4),
        "may" => Some(5),
        "jun" => Some(6),
        "jul" => Some(7),
        "ago" | "aug" => Some(8),
        "sep" | "sept" => Some(9),
        "oct" => Some(10),
        "nov" => Some(11),
        "dic" | "dec" => Some(12),
        _ => None,
    }
}

/// Intenta leer una fecha al inicio de una línea de extracto PDF de Trade Republic.
/// Soporta `DD MMM YYYY` (ES/EN), `DD/MM/YYYY`, `DD.MM.YYYY` y `YYYY-MM-DD`.
fn extraer_fecha_inicio(tokens: &[&str]) -> Option<(NaiveDate, usize)> {
    let primero = *tokens.first()?;
    for fmt in ["%d/%m/%Y", "%d.%m.%Y", "%Y-%m-%d"] {
        if let Ok(f) = NaiveDate::parse_from_str(primero, fmt) {
            return Some((f, 1));
        }
    }

    if tokens.len() >= 3 {
        let dia: u32 = tokens[0].parse().ok()?;
        let mes = mes_desde_abreviatura(tokens[1])?;
        let anio: i32 = tokens[2].parse().ok()?;
        let fecha = NaiveDate::from_ymd_opt(anio, mes, dia)?;
        return Some((fecha, 3));
    }

    None
}

/// Extrae todos los importes en euros (`1.234,56 €`, `-32,10€`, `+18,45 €`) de una línea.
fn extraer_importes_eur(tokens: &[&str]) -> Vec<(usize, Dinero, bool)> {
    let mut hallados = Vec::new();
    for (idx, tok) in tokens.iter().enumerate() {
        let sin_euro = tok.trim_end_matches('€');
        let sigue_euro = tokens.get(idx + 1).is_some_and(|s| *s == "€");
        if sin_euro.len() == tok.len() && !sigue_euro {
            continue;
        }
        let tiene_signo = sin_euro.starts_with('-') || sin_euro.starts_with('+');
        if let Ok(dinero) =
            Dinero::parsear_europeo(sin_euro).or_else(|_| Dinero::parsear_decimal(sin_euro, '.'))
        {
            hallados.push((idx, dinero, tiene_signo));
        }
    }
    hallados
}

fn es_gasto_por_texto(descripcion: &str) -> bool {
    let baja = descripcion.to_lowercase();
    let es_ingreso = [
        "interés",
        "interes",
        "dividendo",
        "reembolso",
        "ingreso",
        "abono",
        "interest",
        "dividend",
        "refund",
        "deposit",
    ]
    .iter()
    .any(|kw| baja.contains(kw));
    if es_ingreso {
        return false;
    }

    [
        "pago",
        "compra",
        "tarjeta",
        "retirada",
        "comisión",
        "comision",
        "card",
        "withdrawal",
        "fee",
        "send",
    ]
    .iter()
    .any(|kw| baja.contains(kw))
}

/// Parsea el texto plano extraído de un extracto PDF de Trade Republic.
///
/// En los extractos de Trade Republic cada movimiento suele incluir fecha al
/// inicio, tipo/concepto e importe en `€` (a veces seguido del saldo acumulado
/// al final de la línea, por lo que se toma el primer importe como movimiento).
fn parsear_texto_pdf(texto: &str) -> ResultadoImportacion {
    let mut resultado = ResultadoImportacion::default();

    for linea in texto.lines() {
        let tokens: Vec<&str> = linea.split_whitespace().collect();
        let Some((fecha, inicio_desc)) = extraer_fecha_inicio(&tokens) else {
            continue;
        };

        let importes = extraer_importes_eur(&tokens[inicio_desc..]);
        let Some(&(pos_rel, mut importe, tiene_signo)) = importes.first() else {
            continue;
        };

        let desc_tokens = &tokens[inicio_desc..inicio_desc + pos_rel];
        let concepto = desc_tokens.join(" ");
        if concepto.is_empty() {
            continue;
        }

        // En extractos con columnas ENTRADA / SALIDA sin signo explícito,
        // inferimos signo negativo para operaciones claramente salientes.
        if !tiene_signo && importe.centimos() > 0 && es_gasto_por_texto(&concepto) {
            importe = Dinero::desde_centimos(-importe.centimos());
        }

        resultado.movimientos.push(Movimiento {
            banco: Banco::TradeRepublic,
            cuenta: CUENTA_EFECTIVO.to_string(),
            fecha,
            importe,
            comision: Dinero::CERO,
            divisa: "EUR".to_string(),
            concepto,
            categoria: None,
            huella: String::new(),
        });
    }

    if resultado.movimientos.is_empty() {
        resultado.errores.push(ErrorFila {
            fila: 1,
            columna: "pdf",
            motivo: "no se detectaron movimientos reconocibles en el texto del PDF".to_string(),
        });
    }

    asignar_huellas(&mut resultado.movimientos);
    resultado
}

fn importar_pdf(bytes: &[u8]) -> ResultadoImportacion {
    match pdf_extract::extract_text_from_mem(bytes) {
        Ok(texto) => parsear_texto_pdf(&texto),
        Err(_) => ResultadoImportacion {
            errores: vec![ErrorFila {
                fila: 1,
                columna: "archivo",
                motivo: "no se pudo extraer el texto del archivo PDF".to_string(),
            }],
            ..Default::default()
        },
    }
}

impl Importador for ImportadorTradeRepublic {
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

        if bytes.starts_with(MAGIC_PDF) {
            importar_pdf(&bytes)
        } else {
            importar_csv(&bytes)
        }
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

    #[test]
    fn parsea_texto_de_extracto_pdf_en_espanol_e_ingles() {
        let texto_pdf = "\
TRADE REPUBLIC BANK GMBH
EXTRACTO DE CUENTA
FECHA TIPO DESCRIPCIÓN ENTRADA SALIDA SALDO
01 ene 2026 Interés Pago de intereses 18,45 € 1.018,45 €
08 ene. 2026 Transacción con tarjeta Supermercado Sintetico 32,10 € 986,35 €
15 Jan 2026 Transfer Ingreso ahorro +300,00 € 1.286,35 €
20/01/2026 Card Cafeteria Plaza -3,00 € 1.283,35 €
Página 1 de 1
";
        let res = parsear_texto_pdf(texto_pdf);
        assert!(res.errores.is_empty(), "errores: {:?}", res.errores);
        assert_eq!(res.movimientos.len(), 4);

        assert_eq!(res.movimientos[0].importe, Dinero::desde_centimos(1_845));
        assert_eq!(res.movimientos[1].importe, Dinero::desde_centimos(-3_210));
        assert_eq!(res.movimientos[2].importe, Dinero::desde_centimos(30_000));
        assert_eq!(res.movimientos[3].importe, Dinero::desde_centimos(-300));
    }

    #[test]
    fn pdf_corrupto_devuelve_error_limpio_sin_panico() {
        let corrupto = b"%PDF-1.4 contenido roto";
        let res = ImportadorTradeRepublic.importar(&corrupto[..]);
        assert!(res.movimientos.is_empty());
        assert_eq!(res.errores.len(), 1);
        assert_eq!(res.errores[0].columna, "archivo");
    }
}
