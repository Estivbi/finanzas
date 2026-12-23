//! Importador CSV genérico con mapeo configurable de columnas.
//!
//! Permite importar extractos de cualquier banco (ING, CaixaBank, Santander, N26,
//! MyInvestor, etc.) indicando los nombres de columna para fecha, concepto e importe
//! (y opcionalmente divisa y nombre de cuenta/banco).
//!
//! Invariantes:
//! - Dinero siempre en céntimos exactos (`Dinero(i64)`), nunca `f64`.
//! - Sin `unwrap()` sobre datos de entrada.
//! - Los errores nunca exponen importes ni conceptos reales.

use std::io::Read;

use chrono::NaiveDate;
use csv::{ReaderBuilder, StringRecord};

use crate::importadores::{Importador, ResultadoImportacion, asignar_huellas};
use crate::modelo::{Banco, Dinero, ErrorFila, Movimiento, TipoMovimiento};

/// Configuración del mapeo de columnas para un extracto CSV genérico.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigCsvGenerico {
    /// Etiqueta de cuenta/banco para identificar el origen (p. ej. `"ING"`, `"CaixaBank"`).
    pub cuenta: String,
    /// Nombre exacto de la columna de fecha en la cabecera.
    pub col_fecha: String,
    /// Nombre exacto de la columna de concepto/descripción en la cabecera.
    pub col_concepto: String,
    /// Nombre exacto de la columna de importe en la cabecera.
    pub col_importe: String,
    /// Columna opcional de divisa (ISO-4217). Si falta o viene vacía se usa `divisa_defecto`.
    pub col_divisa: Option<String>,
    /// Divisa por defecto (p. ej. `"EUR"`).
    pub divisa_defecto: String,
    /// Delimitador explícito (`b','`, `b';'`, `b'\t'`). Si es `None`, se autodetecta.
    pub delimitador: Option<u8>,
}

/// Importador CSV configurable para cualquier banco.
pub struct ImportadorGenerico {
    config: ConfigCsvGenerico,
}

impl ImportadorGenerico {
    pub fn nuevo(config: ConfigCsvGenerico) -> Self {
        Self { config }
    }
}

impl Importador for ImportadorGenerico {
    fn importar<R: Read>(&self, mut lector: R) -> ResultadoImportacion {
        let mut resultado = ResultadoImportacion::default();

        let mut crudo = String::new();
        if lector.read_to_string(&mut crudo).is_err() {
            resultado.errores.push(ErrorFila {
                fila: 1,
                columna: "archivo",
                motivo: "no se pudo leer el archivo como texto UTF-8".to_string(),
            });
            return resultado;
        }

        let limpio = crudo.strip_prefix('\u{feff}').unwrap_or(&crudo);
        let primera_linea = limpio.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
        if primera_linea.is_empty() {
            resultado.errores.push(ErrorFila {
                fila: 1,
                columna: "cabecera",
                motivo: "el archivo CSV está vacío".to_string(),
            });
            return resultado;
        }

        let delimitador = self
            .config
            .delimitador
            .unwrap_or_else(|| detectar_delimitador(primera_linea));

        let mut reader = ReaderBuilder::new()
            .delimiter(delimitador)
            .flexible(true)
            .trim(csv::Trim::All)
            .from_reader(limpio.as_bytes());

        let cabeceras = match reader.headers() {
            Ok(h) => h.clone(),
            Err(_) => {
                resultado.errores.push(ErrorFila {
                    fila: 1,
                    columna: "cabecera",
                    motivo: "no se pudo leer la cabecera CSV".to_string(),
                });
                return resultado;
            }
        };

        let idx_fecha = match buscar_columna(&cabeceras, &self.config.col_fecha) {
            Some(i) => i,
            None => {
                resultado.errores.push(ErrorFila {
                    fila: 1,
                    columna: "fecha",
                    motivo: "no se encontró la columna de fecha indicada".to_string(),
                });
                return resultado;
            }
        };

        let idx_concepto = match buscar_columna(&cabeceras, &self.config.col_concepto) {
            Some(i) => i,
            None => {
                resultado.errores.push(ErrorFila {
                    fila: 1,
                    columna: "concepto",
                    motivo: "no se encontró la columna de concepto indicada".to_string(),
                });
                return resultado;
            }
        };

        let idx_importe = match buscar_columna(&cabeceras, &self.config.col_importe) {
            Some(i) => i,
            None => {
                resultado.errores.push(ErrorFila {
                    fila: 1,
                    columna: "importe",
                    motivo: "no se encontró la columna de importe indicada".to_string(),
                });
                return resultado;
            }
        };

        let idx_divisa = self
            .config
            .col_divisa
            .as_deref()
            .filter(|c| !c.trim().is_empty())
            .and_then(|c| buscar_columna(&cabeceras, c));

        let cuenta = if self.config.cuenta.trim().is_empty() {
            "Otro banco".to_string()
        } else {
            self.config.cuenta.trim().to_string()
        };

        let divisa_defecto = if self.config.divisa_defecto.trim().is_empty() {
            "EUR".to_string()
        } else {
            self.config.divisa_defecto.trim().to_ascii_uppercase()
        };

        for (indice, registro) in reader.records().enumerate() {
            let num_fila = indice + 2;
            let fila = match registro {
                Ok(r) => r,
                Err(_) => {
                    resultado.errores.push(ErrorFila {
                        fila: num_fila,
                        columna: "fila",
                        motivo: "registro CSV mal formado".to_string(),
                    });
                    continue;
                }
            };

            if fila.iter().all(|c| c.trim().is_empty()) {
                resultado.omitidos += 1;
                continue;
            }

            let texto_fecha = fila.get(idx_fecha).unwrap_or("").trim();
            let fecha = match parsear_fecha_flexible(texto_fecha) {
                Some(f) => f,
                None => {
                    resultado.errores.push(ErrorFila {
                        fila: num_fila,
                        columna: "fecha",
                        motivo: "formato de fecha no reconocido".to_string(),
                    });
                    continue;
                }
            };

            let concepto = fila.get(idx_concepto).unwrap_or("").trim();
            if concepto.is_empty() {
                resultado.errores.push(ErrorFila {
                    fila: num_fila,
                    columna: "concepto",
                    motivo: "concepto vacío".to_string(),
                });
                continue;
            }

            let texto_importe = fila.get(idx_importe).unwrap_or("").trim();
            let importe = match parsear_importe_flexible(texto_importe) {
                Ok(d) => d,
                Err(motivo) => {
                    resultado.errores.push(ErrorFila {
                        fila: num_fila,
                        columna: "importe",
                        motivo: motivo.to_string(),
                    });
                    continue;
                }
            };

            let divisa = idx_divisa
                .and_then(|i| fila.get(i))
                .map(|s| s.trim().to_ascii_uppercase())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| divisa_defecto.clone());

            resultado.movimientos.push(Movimiento {
                banco: Banco::Otro,
                cuenta: cuenta.clone(),
                fecha,
                importe,
                comision: Dinero::CERO,
                divisa,
                concepto: concepto.to_string(),
                categoria: None,
                tipo: TipoMovimiento::Operativo,
                huella: String::new(),
            });
        }

        asignar_huellas(&mut resultado.movimientos);
        resultado
    }
}

fn detectar_delimitador(linea_cabecera: &str) -> u8 {
    let punto_coma = linea_cabecera.matches(';').count();
    let coma = linea_cabecera.matches(',').count();
    let tab = linea_cabecera.matches('\t').count();

    if tab > punto_coma && tab > coma {
        b'\t'
    } else if punto_coma >= coma && punto_coma > 0 {
        b';'
    } else {
        b','
    }
}

fn buscar_columna(cabeceras: &StringRecord, buscada: &str) -> Option<usize> {
    let objetivo = buscada.trim().to_lowercase();
    cabeceras
        .iter()
        .position(|h| h.trim().trim_start_matches('\u{feff}').to_lowercase() == objetivo)
}

fn parsear_fecha_flexible(texto: &str) -> Option<NaiveDate> {
    let limpio = texto.trim();
    if limpio.is_empty() {
        return None;
    }

    // Si trae hora (`YYYY-MM-DD HH:MM:SS` o `YYYY-MM-DDTHH:MM:SS`), quedarnos con la parte de fecha.
    let solo_fecha = limpio.split([' ', 'T']).next().unwrap_or(limpio).trim();

    const FORMATOS: &[&str] = &["%Y-%m-%d", "%d/%m/%Y", "%d-%m-%Y", "%d.%m.%Y", "%Y/%m/%d"];

    for fmt in FORMATOS {
        if let Ok(fecha) = NaiveDate::parse_from_str(solo_fecha, fmt) {
            return Some(fecha);
        }
    }
    None
}

/// Parsea importes en formato europeo (`-1.050,25`, `-18,90`) o anglosajón (`-1,050.25`, `-18.90`),
/// limpiando símbolos monetarios (`€`, `$`, `EUR`, espacios) sin pasar jamás por `f64`.
fn parsear_importe_flexible(texto: &str) -> Result<Dinero, &'static str> {
    let sin_moneda: String = texto
        .replace(['€', '$', '£', '\u{a0}'], "")
        .replace("EUR", "")
        .replace("USD", "")
        .replace("GBP", "")
        .trim()
        .replace(' ', "");

    if sin_moneda.is_empty() {
        return Err("importe vacío");
    }

    let tiene_coma = sin_moneda.contains(',');
    let tiene_punto = sin_moneda.contains('.');

    if tiene_coma && tiene_punto {
        let ultima_coma = sin_moneda.rfind(',').unwrap_or(0);
        let ultimo_punto = sin_moneda.rfind('.').unwrap_or(0);
        if ultima_coma > ultimo_punto {
            // Formato europeo: 1.234,56
            Dinero::parsear_europeo(&sin_moneda)
        } else {
            // Formato anglosajón: 1,234.56 → quitamos separadores de miles `,` validando grupos de 3
            parsear_anglosajon_con_miles(&sin_moneda)
        }
    } else if tiene_coma {
        Dinero::parsear_europeo(&sin_moneda)
    } else {
        Dinero::parsear_decimal(&sin_moneda, '.')
    }
}

fn parsear_anglosajon_con_miles(texto: &str) -> Result<Dinero, &'static str> {
    let (signo, sin_signo) = if let Some(r) = texto.strip_prefix('-') {
        ("-", r)
    } else if let Some(r) = texto.strip_prefix('+') {
        ("+", r)
    } else {
        ("", texto)
    };

    let mut partes = sin_signo.split('.');
    let entera = partes.next().unwrap_or("");
    let decimal = partes.next();
    if partes.next().is_some() {
        return Err("más de un separador decimal");
    }

    let mut grupos = entera.split(',');
    let primero = grupos.next().unwrap_or("");
    if primero.is_empty() || primero.len() > 3 || !primero.bytes().all(|b| b.is_ascii_digit()) {
        return Err("separador de miles inválido");
    }

    let mut normalizado = String::with_capacity(texto.len());
    normalizado.push_str(signo);
    normalizado.push_str(primero);

    for grupo in grupos {
        if grupo.len() != 3 || !grupo.bytes().all(|b| b.is_ascii_digit()) {
            return Err("separador de miles inválido");
        }
        normalizado.push_str(grupo);
    }

    if let Some(dec) = decimal {
        normalizado.push('.');
        normalizado.push_str(dec);
    }

    Dinero::parsear_decimal(&normalizado, '.')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config_ing() -> ConfigCsvGenerico {
        ConfigCsvGenerico {
            cuenta: "ING".to_string(),
            col_fecha: "Fecha".to_string(),
            col_concepto: "Descripción".to_string(),
            col_importe: "Importe".to_string(),
            col_divisa: Some("Divisa".to_string()),
            divisa_defecto: "EUR".to_string(),
            delimitador: None,
        }
    }

    #[test]
    fn importa_csv_europeo_con_punto_y_coma_y_bom() {
        let csv = "\u{feff}Fecha;Descripción;Importe;Divisa\n\
                   15/01/2026;Nómina Empresa;2.350,00 €;EUR\n\
                   18/01/2026;Supermercado Barrio;-64,50 €;EUR\n";

        let res = ImportadorGenerico::nuevo(config_ing()).importar(csv.as_bytes());
        assert!(
            res.errores.is_empty(),
            "errores inesperados: {:?}",
            res.errores
        );
        assert_eq!(res.movimientos.len(), 2);
        assert_eq!(res.movimientos[0].banco, Banco::Otro);
        assert_eq!(res.movimientos[0].cuenta, "ING");
        assert_eq!(res.movimientos[0].importe, Dinero::desde_centimos(235_000));
        assert_eq!(res.movimientos[1].importe, Dinero::desde_centimos(-6_450));
    }

    #[test]
    fn importa_csv_anglosajon_con_comas_y_fechas_iso() {
        let csv = "Date,Description,Amount\n\
                   2026-01-20 14:30:00,Monthly Salary,\"3,100.50\"\n\
                   2026-01-22,Coffee Shop,-4.25\n";

        let cfg = ConfigCsvGenerico {
            cuenta: "N26".to_string(),
            col_fecha: "Date".to_string(),
            col_concepto: "Description".to_string(),
            col_importe: "Amount".to_string(),
            col_divisa: None,
            divisa_defecto: "EUR".to_string(),
            delimitador: None,
        };

        let res = ImportadorGenerico::nuevo(cfg).importar(csv.as_bytes());
        assert!(
            res.errores.is_empty(),
            "errores inesperados: {:?}",
            res.errores
        );
        assert_eq!(res.movimientos.len(), 2);
        assert_eq!(res.movimientos[0].importe, Dinero::desde_centimos(310_050));
        assert_eq!(res.movimientos[1].importe, Dinero::desde_centimos(-425));
        assert_eq!(res.movimientos[1].divisa, "EUR");
    }

    #[test]
    fn columna_faltante_devuelve_error_limpio_sin_panico() {
        let csv = "Fecha;Concepto;Importe\n15/01/2026;Algo;-10,00\n";
        let res = ImportadorGenerico::nuevo(config_ing()).importar(csv.as_bytes());
        assert!(res.movimientos.is_empty());
        assert_eq!(res.errores.len(), 1);
        assert_eq!(res.errores[0].columna, "concepto");
    }

    #[test]
    fn fila_rota_no_aborta_ni_filtra_datos_sensibles() {
        let csv = "Fecha;Descripción;Importe;Divisa\n\
                   fecha-mala;SECRETO_CONFIDENCIAL;-99,99;EUR\n\
                   20/01/2026;Panadería;-3,40;EUR\n";

        let res = ImportadorGenerico::nuevo(config_ing()).importar(csv.as_bytes());
        assert_eq!(res.movimientos.len(), 1);
        assert_eq!(res.errores.len(), 1);
        assert_eq!(res.errores[0].fila, 2);
        assert!(!res.errores[0].motivo.contains("SECRETO_CONFIDENCIAL"));
        assert!(!res.errores[0].motivo.contains("99,99"));
    }
}
