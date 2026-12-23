//! Tipos fundamentales del dominio financiero.
//!
//! El dinero se representa siempre en céntimos con signo (`i64`) para eliminar
//! errores de precisión IEEE-754. Los errores de parseo solo registran fila,
//! columna y motivo técnico — nunca importes ni conceptos reales.

use std::fmt;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

/// Importe monetario exacto en céntimos con signo (`+` ingreso, `-` gasto).
///
/// Invariante: ningún valor pasa jamás por coma flotante (`f32`/`f64`).
/// Se serializa como entero en céntimos (`i64`).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct Dinero(i64);

impl Dinero {
    pub const CERO: Self = Self(0);

    pub const fn desde_centimos(centimos: i64) -> Self {
        Self(centimos)
    }

    pub const fn centimos(self) -> i64 {
        self.0
    }

    /// Parsea un importe decimal (p. ej. `"-18.90"`, `"2400"`, `"-0.5"`) a céntimos
    /// exactos sin usar coma flotante. Rechaza más de 2 decimales para no truncar
    /// dinero en silencio.
    pub fn parsear_decimal(texto: &str, separador_decimal: char) -> Result<Self, &'static str> {
        let limpio = texto.trim();
        if limpio.is_empty() {
            return Err("importe vacío");
        }

        let (negativo, sin_signo) = if let Some(resto) = limpio.strip_prefix('-') {
            (true, resto)
        } else if let Some(resto) = limpio.strip_prefix('+') {
            (false, resto)
        } else {
            (false, limpio)
        };

        let mut partes = sin_signo.split(separador_decimal);
        let parte_entera = partes.next().unwrap_or("");
        let parte_decimal = partes.next();
        if partes.next().is_some() {
            return Err("más de un separador decimal");
        }

        if parte_entera.is_empty() || !parte_entera.bytes().all(|b| b.is_ascii_digit()) {
            return Err("parte entera inválida");
        }

        let unidades: i64 = parte_entera.parse().map_err(|_| "importe fuera de rango")?;

        let centimos_frac: i64 = match parte_decimal {
            None => 0,
            Some("") => return Err("parte decimal vacía"),
            Some(dec) if dec.len() > 2 => return Err("más de dos decimales"),
            Some(dec) if !dec.bytes().all(|b| b.is_ascii_digit()) => {
                return Err("parte decimal inválida");
            }
            Some(dec) => {
                let valor: i64 = dec.parse().map_err(|_| "parte decimal inválida")?;
                if dec.len() == 1 { valor * 10 } else { valor }
            }
        };

        let magnitud = unidades
            .checked_mul(100)
            .and_then(|u| u.checked_add(centimos_frac))
            .ok_or("importe fuera de rango")?;

        let total = if negativo {
            magnitud.checked_neg().ok_or("importe fuera de rango")?
        } else {
            magnitud
        };

        Ok(Self(total))
    }

    /// Parsea un importe en formato europeo con separador de miles `.` opcional
    /// y coma decimal `,` (p. ej. `"-1.050,25"`, `"2.400,00"`, `"-18,90"`).
    ///
    /// Exige grupos de exactamente 3 dígitos tras cada `.` para evitar confundir
    /// un importe anglosajón (`"-18.90"`) con separador de miles.
    pub fn parsear_europeo(texto: &str) -> Result<Self, &'static str> {
        let limpio = texto.trim();
        if limpio.is_empty() {
            return Err("importe vacío");
        }

        let (signo, sin_signo) = if let Some(resto) = limpio.strip_prefix('-') {
            ("-", resto)
        } else if let Some(resto) = limpio.strip_prefix('+') {
            ("+", resto)
        } else {
            ("", limpio)
        };

        let mut partes = sin_signo.split(',');
        let entera = partes.next().unwrap_or("");
        let decimal = partes.next();
        if partes.next().is_some() {
            return Err("más de un separador decimal");
        }

        if !entera.contains('.') {
            return Self::parsear_decimal(limpio, ',');
        }

        let mut grupos = entera.split('.');
        let primero = grupos.next().unwrap_or("");
        if primero.is_empty() || primero.len() > 3 || !primero.bytes().all(|b| b.is_ascii_digit()) {
            return Err("separador de miles inválido");
        }

        let mut normalizado = String::with_capacity(limpio.len());
        normalizado.push_str(signo);
        normalizado.push_str(primero);

        for grupo in grupos {
            if grupo.len() != 3 || !grupo.bytes().all(|b| b.is_ascii_digit()) {
                return Err("separador de miles inválido");
            }
            normalizado.push_str(grupo);
        }

        if let Some(dec) = decimal {
            normalizado.push(',');
            normalizado.push_str(dec);
        }

        Self::parsear_decimal(&normalizado, ',')
    }
}

impl fmt::Display for Dinero {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let signo = if self.0 < 0 { "-" } else { "" };
        // `unsigned_abs` evita desbordamiento si `self.0 == i64::MIN`.
        let abs = self.0.unsigned_abs();
        write!(f, "{signo}{}.{:02}", abs / 100, abs % 100)
    }
}

/// Entidad bancaria soportada por el sistema.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Banco {
    Revolut,
    Bbva,
    TradeRepublic,
    Otro,
}

impl Banco {
    pub const fn codigo(self) -> &'static str {
        match self {
            Self::Revolut => "revolut",
            Self::Bbva => "bbva",
            Self::TradeRepublic => "trade_republic",
            Self::Otro => "otro",
        }
    }

    pub fn desde_codigo(codigo: &str) -> Option<Self> {
        match codigo {
            "revolut" => Some(Self::Revolut),
            "bbva" => Some(Self::Bbva),
            "trade_republic" => Some(Self::TradeRepublic),
            "otro" => Some(Self::Otro),
            _ => None,
        }
    }
}

impl fmt::Display for Banco {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.codigo())
    }
}

/// Naturaleza financiera de un movimiento.
///
/// Solo `Operativo` entra en ingresos reales, gastos reales, tasa de ahorro,
/// recurrentes, metas y sugerencias; el resto se muestra aparte para no
/// distorsionar la foto mensual con préstamos, traspasos o compraventas.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum TipoMovimiento {
    #[default]
    Operativo,
    Traspaso,
    Inversion,
    Extraordinario,
}

impl TipoMovimiento {
    pub const fn codigo(self) -> &'static str {
        match self {
            Self::Operativo => "operativo",
            Self::Traspaso => "traspaso",
            Self::Inversion => "inversion",
            Self::Extraordinario => "extraordinario",
        }
    }

    pub fn desde_codigo(codigo: &str) -> Option<Self> {
        match codigo {
            "operativo" => Some(Self::Operativo),
            "traspaso" => Some(Self::Traspaso),
            "inversion" => Some(Self::Inversion),
            "extraordinario" => Some(Self::Extraordinario),
            _ => None,
        }
    }
}

/// Movimiento bancario normalizado a un modelo común para todos los bancos.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Movimiento {
    pub banco: Banco,
    pub cuenta: String,
    pub fecha: NaiveDate,
    pub importe: Dinero,
    pub comision: Dinero,
    pub divisa: String,
    pub concepto: String,
    pub categoria: Option<String>,
    pub tipo: TipoMovimiento,
    /// Clave determinista para deduplicación idempotente entre importaciones.
    pub huella: String,
}

/// Error localizado en una fila concreta durante la importación.
///
/// Invariante de privacidad: no almacena ni imprime importes, conceptos ni IBAN.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ErrorFila {
    pub fila: usize,
    pub columna: &'static str,
    pub motivo: String,
}

impl fmt::Display for ErrorFila {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "fila {}, columna '{}': {}",
            self.fila, self.columna, self.motivo
        )
    }
}

impl std::error::Error for ErrorFila {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dinero_parsea_positivos_negativos_y_decimales() {
        assert_eq!(
            Dinero::parsear_decimal("2400.00", '.'),
            Ok(Dinero::desde_centimos(240_000))
        );
        assert_eq!(
            Dinero::parsear_decimal("-2.50", '.'),
            Ok(Dinero::desde_centimos(-250))
        );
        assert_eq!(
            Dinero::parsear_decimal("-0.05", '.'),
            Ok(Dinero::desde_centimos(-5))
        );
        assert_eq!(
            Dinero::parsear_decimal("10", '.'),
            Ok(Dinero::desde_centimos(1_000))
        );
        assert_eq!(
            Dinero::parsear_decimal("  +12.5 ", '.'),
            Ok(Dinero::desde_centimos(1_250))
        );
        assert_eq!(Dinero::parsear_decimal("-0.00", '.'), Ok(Dinero::CERO));
        assert_eq!(
            Dinero::parsear_decimal("18,90", ','),
            Ok(Dinero::desde_centimos(1_890))
        );
    }

    #[test]
    fn dinero_rechaza_entradas_invalidas_y_desbordamiento() {
        assert!(Dinero::parsear_decimal("", '.').is_err());
        assert!(Dinero::parsear_decimal("   ", '.').is_err());
        assert!(Dinero::parsear_decimal("abc", '.').is_err());
        assert!(Dinero::parsear_decimal("12.345", '.').is_err());
        assert!(Dinero::parsear_decimal("12.", '.').is_err());
        assert!(Dinero::parsear_decimal(".50", '.').is_err());
        assert!(Dinero::parsear_decimal("1.2.3", '.').is_err());
        assert!(Dinero::parsear_decimal("999999999999999999.99", '.').is_err());
    }

    #[test]
    fn dinero_formatea_con_signo_y_dos_decimales() {
        assert_eq!(Dinero::CERO.to_string(), "0.00");
        assert_eq!(Dinero::desde_centimos(240_000).to_string(), "2400.00");
        assert_eq!(Dinero::desde_centimos(-5).to_string(), "-0.05");
        assert_eq!(Dinero::desde_centimos(-1_890).to_string(), "-18.90");
    }

    #[test]
    fn dinero_parsea_formato_europeo_con_miles_y_rechaza_agrupacion_invalida() {
        assert_eq!(
            Dinero::parsear_europeo("2.400,00"),
            Ok(Dinero::desde_centimos(240_000))
        );
        assert_eq!(
            Dinero::parsear_europeo("-1.050,25"),
            Ok(Dinero::desde_centimos(-105_025))
        );
        assert_eq!(
            Dinero::parsear_europeo("1.234.567,89"),
            Ok(Dinero::desde_centimos(123_456_789))
        );
        assert_eq!(
            Dinero::parsear_europeo("-18,90"),
            Ok(Dinero::desde_centimos(-1_890))
        );
        assert_eq!(
            Dinero::parsear_europeo("500"),
            Ok(Dinero::desde_centimos(50_000))
        );

        // No debe confundir formato anglosajón ni miles mal agrupados
        assert!(Dinero::parsear_europeo("-18.90").is_err());
        assert!(Dinero::parsear_europeo("1.2,34").is_err());
        assert!(Dinero::parsear_europeo("1234.567,00").is_err());
        assert!(Dinero::parsear_europeo(".500,00").is_err());
        assert!(Dinero::parsear_europeo("1..000,00").is_err());
    }
}
