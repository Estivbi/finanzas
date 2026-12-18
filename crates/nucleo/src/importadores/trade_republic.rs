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
                // El export actual usa minúsculas (`date`, `amount`…) y el antiguo capitalizado.
                .position(|c| {
                    c.trim_start_matches('\u{feff}')
                        .trim()
                        .eq_ignore_ascii_case(nombre)
                })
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
            tipo: crate::modelo::TipoMovimiento::Operativo,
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

/// Extrae todos los importes en euros (`1.234,56 €`, `-32,10€`, `+18,45 €`) de una lista de tokens.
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
        "rentabilidad",
        "reembolso",
        "ingreso",
        "abono",
        "sell trade",
        "incoming transfer",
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
        "buy trade",
        "outgoing transfer",
        "transacción con tarjeta",
        "transaccion con tarjeta",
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

fn es_linea_corte_pagina(linea: &str) -> bool {
    let mayus = linea.to_uppercase();
    mayus.starts_with("TRADE REPUBLIC BANK")
        || mayus.starts_with("RESUMEN DEL BALANCE")
        || mayus.starts_with("NOTAS SOBRE EL EXTRACTO")
        || mayus.starts_with("CONFIRMACIÓN DE LA VALIDEZ")
        || mayus.starts_with("CONFIRMACION DE LA VALIDEZ")
        || mayus.starts_with("CREADO EN ")
        || mayus.starts_with("FECHA TIPO")
}

/// Detecta si los tokens en `tokens[idx..]` forman una fecha (`DD mmm YYYY`,
/// `DD/MM/YYYY`, `DD.MM.YYYY` o `YYYY-MM-DD`) independientemente de los saltos de línea.
fn detectar_fecha_en_tokens(tokens: &[&str], idx: usize) -> Option<(NaiveDate, usize)> {
    let tok = *tokens.get(idx)?;
    for fmt in ["%d/%m/%Y", "%d.%m.%Y", "%Y-%m-%d"] {
        if let Ok(f) = NaiveDate::parse_from_str(tok, fmt) {
            return Some((f, 1));
        }
    }

    if idx + 2 < tokens.len()
        && let (Ok(dia), Some(mes), Ok(anio)) = (
            tokens[idx].parse::<u32>(),
            mes_desde_abreviatura(tokens[idx + 1]),
            tokens[idx + 2].parse::<i32>(),
        )
        && (2000..=2100).contains(&anio)
        && let Some(fecha) = NaiveDate::from_ymd_opt(anio, mes, dia)
    {
        return Some((fecha, 3));
    }

    None
}

/// Parsea el texto plano extraído de un extracto PDF de Trade Republic usando
/// un flujo de tokens independiente de cómo `pdf-extract` parta las líneas.
fn parsear_texto_pdf(texto: &str) -> ResultadoImportacion {
    let mut resultado = ResultadoImportacion::default();

    if texto.trim().is_empty() {
        resultado.errores.push(ErrorFila {
            fila: 1,
            columna: "pdf",
            motivo: "el PDF no devolvió texto extraíble (0 caracteres)".to_string(),
        });
        return resultado;
    }

    // Balance inicial desde la sección "Cuenta corriente <saldo> € ..." si existe.
    let mut balance_previo: Option<i64> = None;
    for linea in texto.split(['\n', '\r']) {
        if linea.trim().to_lowercase().starts_with("cuenta corriente") {
            let toks: Vec<&str> = linea.split_whitespace().collect();
            if let Some(&(_, saldo_ini, _)) = extraer_importes_eur(&toks).first() {
                balance_previo = Some(saldo_ini.centimos());
                break;
            }
        }
    }

    // Acotar el texto al cuerpo de transacciones si existen marcadores estándar.
    let texto_mayus = texto.to_uppercase();
    let inicio_cuerpo = texto_mayus
        .find("TRANSACCIONES DE CUENTA")
        .or_else(|| texto_mayus.find("ACCOUNT TRANSACTIONS"))
        .unwrap_or(0);
    let fin_cuerpo = texto_mayus[inicio_cuerpo..]
        .find("RESUMEN DEL BALANCE")
        .or_else(|| texto_mayus[inicio_cuerpo..].find("BALANCE OVERVIEW"))
        .map(|pos| inicio_cuerpo + pos)
        .unwrap_or(texto.len());

    // Filtrar líneas de cabecera/pie repetidas en cada página antes de tokenizar.
    let mut limpio = String::with_capacity(fin_cuerpo - inicio_cuerpo);
    for linea in texto[inicio_cuerpo..fin_cuerpo].split(['\n', '\r']) {
        let l = linea.trim();
        if l.is_empty() || es_linea_corte_pagina(l) {
            continue;
        }
        limpio.push_str(l);
        limpio.push(' ');
    }

    let tokens: Vec<&str> = limpio.split_whitespace().collect();
    let mut posiciones_fecha: Vec<(usize, NaiveDate, usize)> = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        if let Some((fecha, consumidos)) = detectar_fecha_en_tokens(&tokens, i) {
            posiciones_fecha.push((i, fecha, consumidos));
            i += consumidos;
        } else {
            i += 1;
        }
    }

    for (idx_pos, &(inicio, fecha, consumidos)) in posiciones_fecha.iter().enumerate() {
        let fin = posiciones_fecha
            .get(idx_pos + 1)
            .map(|&(p, _, _)| p)
            .unwrap_or(tokens.len());
        let bloque = &tokens[inicio + consumidos..fin];

        let importes = extraer_importes_eur(bloque);
        let Some(&(pos_importe, mut importe, tiene_signo)) = importes.first() else {
            continue;
        };

        let balance_actual = if importes.len() >= 2 {
            Some(importes[importes.len() - 1].1.centimos())
        } else {
            None
        };

        let concepto = bloque[..pos_importe].join(" ");
        if concepto.is_empty() {
            if let Some(bal) = balance_actual {
                balance_previo = Some(bal);
            }
            continue;
        }

        if !tiene_signo && importe.centimos() > 0 {
            let es_negativo = match (balance_previo, balance_actual) {
                (Some(prev), Some(act)) if act != prev => act < prev,
                _ => es_gasto_por_texto(&concepto),
            };
            if es_negativo {
                importe = Dinero::desde_centimos(-importe.centimos());
            }
        }

        if let Some(bal) = balance_actual {
            balance_previo = Some(bal);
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
            tipo: crate::modelo::TipoMovimiento::Operativo,
            huella: String::new(),
        });
    }

    if resultado.movimientos.is_empty() {
        let total_euros = extraer_importes_eur(&tokens).len();
        resultado.errores.push(ErrorFila {
            fila: 1,
            columna: "pdf",
            motivo: format!(
                "no se detectaron movimientos reconocibles (texto: {} chars, fechas: {}, importes €: {})",
                texto.len(),
                posiciones_fecha.len(),
                total_euros
            ),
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

        // Según la especificación PDF, `%PDF-` puede aparecer dentro de los primeros 1024 bytes.
        let es_pdf = bytes
            .get(..bytes.len().min(1024))
            .is_some_and(|cab| cab.windows(MAGIC_PDF.len()).any(|w| w == MAGIC_PDF));

        if es_pdf {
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
    fn cabecera_en_minusculas_y_entrecomillada_del_export_actual() {
        // Cabecera del export actual de Trade Republic: minúsculas, comillas y columnas extra.
        // Datos 100% sintéticos.
        let csv_datos = "\
\"datetime\",\"date\",\"account_type\",\"category\",\"type\",\"asset_class\",\"name\",\"symbol\",\"shares\",\"price\",\"amount\",\"fee\",\"tax\",\"currency\",\"original_amount\",\"original_currency\",\"fx_rate\",\"description\",\"transaction_id\",\"counterparty_name\",\"counterparty_iban\",\"payment_reference\",\"mcc_code\"
\"2026-01-08T10:00:00Z\",\"2026-01-08\",\"DEFAULT\",\"CASH\",\"CARD_TRANSACTION\",\"\",\"\",\"\",\"\",\"\",\"-32.10\",\"\",\"\",\"EUR\",\"\",\"\",\"\",\"Supermercado Centro\",\"id-1\",\"\",\"\",\"\",\"\"
";
        let res = ImportadorTradeRepublic.importar(csv_datos.as_bytes());
        assert!(res.errores.is_empty(), "errores: {:?}", res.errores);
        assert_eq!(res.movimientos.len(), 1);
        assert_eq!(res.movimientos[0].importe, Dinero::desde_centimos(-3_210));
        assert_eq!(res.movimientos[0].concepto, "Supermercado Centro");
        assert_eq!(res.movimientos[0].divisa, "EUR");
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
    fn parsea_texto_pdf_multilinea_con_balance_acumulado() {
        // Fixture 100% sintético con el layout multilínea real de Trade Republic ES.
        let texto_pdf = "\
RESUMEN DE ESTADO DE CUENTA
Cuenta corriente 1.000,00 € 500,00 € 150,00 € 1.350,00 €
TRANSACCIONES DE CUENTA
FECHA TIPO DESCRIPCIÓN
01 oct
2026
Interés Interest payment 10,00 € 1.010,00 €
13 oct
2026
Operar Buy trade XX0000000001 EMPRESA EJEMPLO, quantity: 1 50,00 € 960,00 €
20 oct
2026
Transferencia
Outgoing transfer for Cuenta Destino
100,00 € 860,00 €
26 oct
2026
Operar Sell trade XX0000000001 EMPRESA EJEMPLO, quantity: 1 60,00 € 920,00 €
28 oct
2026
Transferencia
Incoming transfer from Cuenta Origen
430,00 € 1.350,00 €
29 oct
2026
Transacción con
tarjeta
COMERCIO SINTETICO 25,50 € 1.324,50 €
TRADE REPUBLIC BANK GMBH
Página 1 de 1
";
        let res = parsear_texto_pdf(texto_pdf);
        assert!(res.errores.is_empty(), "errores: {:?}", res.errores);
        assert_eq!(res.movimientos.len(), 6);
        assert_eq!(res.movimientos[0].importe, Dinero::desde_centimos(1_000));
        assert_eq!(res.movimientos[1].importe, Dinero::desde_centimos(-5_000));
        assert_eq!(res.movimientos[2].importe, Dinero::desde_centimos(-10_000));
        assert_eq!(res.movimientos[3].importe, Dinero::desde_centimos(6_000));
        assert_eq!(res.movimientos[4].importe, Dinero::desde_centimos(43_000));
        assert_eq!(res.movimientos[5].importe, Dinero::desde_centimos(-2_550));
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
