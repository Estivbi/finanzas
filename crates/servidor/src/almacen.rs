//! Persistencia local en SQLite usando `rusqlite`.
//!
//! Las migraciones de esquema se versionan con `PRAGMA user_version` para evitar
//! dependencias externas de migración. La deduplicación al importar es atómica
//! gracias a la restricción `UNIQUE(huella)` + `INSERT OR IGNORE`.

use std::path::Path;

use chrono::NaiveDate;
use nucleo::modelo::{Banco, Dinero, Movimiento};
use rusqlite::{Connection, params};

/// Filtros opcionales para consultar movimientos almacenados.
#[derive(Debug, Default)]
pub struct FiltroMovimientos {
    pub banco: Option<Banco>,
    pub desde: Option<NaiveDate>,
    pub hasta: Option<NaiveDate>,
}

/// Almacén SQLite de movimientos financieros.
pub struct Almacen {
    conn: Connection,
}

impl Almacen {
    /// Abre (o crea) la base de datos en `ruta` y aplica migraciones pendientes.
    pub fn abrir(ruta: &Path) -> Result<Self, rusqlite::Error> {
        let conn = Connection::open(ruta)?;
        Self::inicializar(conn)
    }

    /// Crea una base de datos en memoria para tests unitarios sin tocar disco.
    #[cfg(test)]
    pub fn en_memoria() -> Result<Self, rusqlite::Error> {
        let conn = Connection::open_in_memory()?;
        Self::inicializar(conn)
    }

    fn inicializar(conn: Connection) -> Result<Self, rusqlite::Error> {
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        let mut almacen = Self { conn };
        almacen.migrar()?;
        Ok(almacen)
    }

    fn migrar(&mut self) -> Result<(), rusqlite::Error> {
        let version: u32 = self
            .conn
            .pragma_query_value(None, "user_version", |row| row.get(0))?;

        if version < 1 {
            let tx = self.conn.transaction()?;
            tx.execute_batch(
                "CREATE TABLE IF NOT EXISTS movimientos (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    banco TEXT NOT NULL,
                    cuenta TEXT NOT NULL,
                    fecha TEXT NOT NULL,
                    importe_centimos INTEGER NOT NULL,
                    comision_centimos INTEGER NOT NULL,
                    divisa TEXT NOT NULL,
                    concepto TEXT NOT NULL,
                    huella TEXT NOT NULL UNIQUE
                );
                CREATE INDEX IF NOT EXISTS idx_movimientos_fecha ON movimientos(fecha);",
            )?;
            tx.pragma_update(None, "user_version", 1)?;
            tx.commit()?;
        }

        Ok(())
    }

    /// Inserta un lote de movimientos en una única transacción, ignorando duplicados
    /// por `huella`. Devuelve `(insertados, duplicados)`.
    pub fn insertar_movimientos(
        &mut self,
        movimientos: &[Movimiento],
    ) -> Result<(usize, usize), rusqlite::Error> {
        let tx = self.conn.transaction()?;
        let mut insertados = 0usize;
        let mut duplicados = 0usize;

        {
            let mut stmt = tx.prepare(
                "INSERT OR IGNORE INTO movimientos
                 (banco, cuenta, fecha, importe_centimos, comision_centimos, divisa, concepto, huella)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            )?;

            for mov in movimientos {
                let filas = stmt.execute(params![
                    mov.banco.codigo(),
                    mov.cuenta,
                    mov.fecha.format("%Y-%m-%d").to_string(),
                    mov.importe.centimos(),
                    mov.comision.centimos(),
                    mov.divisa,
                    mov.concepto,
                    mov.huella,
                ])?;
                if filas == 1 {
                    insertados += 1;
                } else {
                    duplicados += 1;
                }
            }
        }

        tx.commit()?;
        Ok((insertados, duplicados))
    }

    /// Lista movimientos aplicando filtros opcionales por banco y rango de fechas,
    /// ordenados de más reciente a más antiguo.
    pub fn listar_movimientos(
        &self,
        filtro: &FiltroMovimientos,
    ) -> Result<Vec<Movimiento>, rusqlite::Error> {
        let banco_cod = filtro.banco.map(Banco::codigo);
        let desde_str = filtro.desde.map(|d| d.format("%Y-%m-%d").to_string());
        let hasta_str = filtro.hasta.map(|d| d.format("%Y-%m-%d").to_string());

        let mut stmt = self.conn.prepare(
            "SELECT banco, cuenta, fecha, importe_centimos, comision_centimos, divisa, concepto, huella
             FROM movimientos
             WHERE (?1 IS NULL OR banco = ?1)
               AND (?2 IS NULL OR fecha >= ?2)
               AND (?3 IS NULL OR fecha <= ?3)
             ORDER BY fecha DESC, id DESC",
        )?;

        let filas = stmt.query_map(params![banco_cod, desde_str, hasta_str], |row| {
            let banco_txt: String = row.get(0)?;
            let banco = Banco::desde_codigo(&banco_txt).ok_or_else(|| {
                rusqlite::Error::FromSqlConversionFailure(
                    0,
                    rusqlite::types::Type::Text,
                    format!("banco desconocido: {banco_txt}").into(),
                )
            })?;

            let fecha_txt: String = row.get(2)?;
            let fecha = NaiveDate::parse_from_str(&fecha_txt, "%Y-%m-%d").map_err(|err| {
                rusqlite::Error::FromSqlConversionFailure(
                    2,
                    rusqlite::types::Type::Text,
                    Box::new(err),
                )
            })?;

            Ok(Movimiento {
                banco,
                cuenta: row.get(1)?,
                fecha,
                importe: Dinero::desde_centimos(row.get(3)?),
                comision: Dinero::desde_centimos(row.get(4)?),
                divisa: row.get(5)?,
                concepto: row.get(6)?,
                huella: row.get(7)?,
            })
        })?;

        let mut movimientos = Vec::new();
        for fila in filas {
            movimientos.push(fila?);
        }
        Ok(movimientos)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mov(banco: Banco, fecha: (i32, u32, u32), centimos: i64, huella: &str) -> Movimiento {
        Movimiento {
            banco,
            cuenta: "Principal".to_string(),
            fecha: NaiveDate::from_ymd_opt(fecha.0, fecha.1, fecha.2).expect("fecha válida"),
            importe: Dinero::desde_centimos(centimos),
            comision: Dinero::CERO,
            divisa: "EUR".to_string(),
            concepto: "Prueba".to_string(),
            huella: huella.to_string(),
        }
    }

    #[test]
    fn inserta_deduplica_y_filtra_por_banco_y_fechas() {
        let mut almacen = Almacen::en_memoria().expect("almacen en memoria");
        let lote = vec![
            mov(Banco::Bbva, (2026, 1, 5), 240_000, "h1"),
            mov(Banco::Revolut, (2026, 1, 20), -1_500, "h2"),
            mov(Banco::TradeRepublic, (2026, 2, 2), 1_845, "h3"),
        ];

        assert_eq!(
            almacen
                .insertar_movimientos(&lote)
                .expect("primera inserción"),
            (3, 0)
        );
        // Reinsertar el mismo lote debe ser 100% idempotente
        assert_eq!(
            almacen
                .insertar_movimientos(&lote)
                .expect("segunda inserción"),
            (0, 3)
        );

        let solo_revolut = almacen
            .listar_movimientos(&FiltroMovimientos {
                banco: Some(Banco::Revolut),
                ..Default::default()
            })
            .expect("listar revolut");
        assert_eq!(solo_revolut.len(), 1);
        assert_eq!(solo_revolut[0].huella, "h2");

        let enero = almacen
            .listar_movimientos(&FiltroMovimientos {
                desde: NaiveDate::from_ymd_opt(2026, 1, 1),
                hasta: NaiveDate::from_ymd_opt(2026, 1, 31),
                ..Default::default()
            })
            .expect("listar enero");
        assert_eq!(enero.len(), 2);
        // Orden descendente por fecha
        assert_eq!(enero[0].huella, "h2");
        assert_eq!(enero[1].huella, "h1");
    }
}
