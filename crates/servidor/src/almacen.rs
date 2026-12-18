//! Persistencia local en SQLite usando `rusqlite`.
//!
//! Las migraciones de esquema se versionan con `PRAGMA user_version` para evitar
//! dependencias externas de migración. La deduplicación al importar es atómica
//! gracias a la restricción `UNIQUE(huella)` + `INSERT OR IGNORE`.

use std::path::Path;

use chrono::NaiveDate;
use nucleo::importadores::normalizar_concepto;
use nucleo::metas::Meta;
use nucleo::modelo::{Banco, Dinero, Movimiento, TipoMovimiento};
use nucleo::reglas::{
    PRIORIDAD_CORRECCION_MANUAL, ReglaCategoria, categorizar_concepto, inferir_tipo_movimiento,
    reglas_por_defecto,
};
use nucleo::traspasos::{Candidato, emparejar_traspasos};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

/// Movimiento almacenado en SQLite con su identificador local.
///
/// Separa el `id` de persistencia del tipo puro `nucleo::Movimiento`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MovimientoPersistido {
    pub id: i64,
    #[serde(flatten)]
    pub movimiento: Movimiento,
}

/// Regla de categorización persistida en SQLite.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReglaPersistida {
    pub id: i64,
    pub patron: String,
    pub categoria: String,
    pub prioridad: i32,
}

/// Meta de ahorro persistida en SQLite con su identificador local.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MetaPersistida {
    pub id: i64,
    #[serde(flatten)]
    pub meta: Meta,
}

impl ReglaPersistida {
    pub fn como_regla(&self) -> ReglaCategoria {
        ReglaCategoria {
            patron: self.patron.clone(),
            categoria: self.categoria.clone(),
            prioridad: self.prioridad,
        }
    }
}

/// Filtros opcionales para consultar movimientos almacenados.
#[derive(Debug, Default)]
pub struct FiltroMovimientos {
    pub banco: Option<Banco>,
    pub desde: Option<NaiveDate>,
    pub hasta: Option<NaiveDate>,
    pub categoria: Option<String>,
    pub tipo: Option<TipoMovimiento>,
}

/// Almacén SQLite de movimientos y reglas financieras.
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
        let mut version: u32 = self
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
            version = 1;
        }

        if version < 2 {
            let tx = self.conn.transaction()?;
            tx.execute_batch(
                "ALTER TABLE movimientos ADD COLUMN categoria TEXT;
                CREATE TABLE IF NOT EXISTS reglas (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    patron TEXT NOT NULL UNIQUE,
                    categoria TEXT NOT NULL,
                    prioridad INTEGER NOT NULL DEFAULT 0
                );",
            )?;

            {
                let mut stmt = tx.prepare(
                    "INSERT OR IGNORE INTO reglas (patron, categoria, prioridad)
                     VALUES (?1, ?2, ?3)",
                )?;
                for regla in reglas_por_defecto() {
                    stmt.execute(params![regla.patron, regla.categoria, regla.prioridad])?;
                }
            }

            tx.pragma_update(None, "user_version", 2)?;
            tx.commit()?;
            version = 2;
        }

        if version < 3 {
            let tx = self.conn.transaction()?;
            tx.execute_batch(
                "CREATE TABLE IF NOT EXISTS metas (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    nombre TEXT NOT NULL UNIQUE,
                    objetivo_centimos INTEGER NOT NULL,
                    ahorrado_centimos INTEGER NOT NULL DEFAULT 0,
                    divisa TEXT NOT NULL DEFAULT 'EUR',
                    fecha_objetivo TEXT NOT NULL
                );",
            )?;
            tx.pragma_update(None, "user_version", 3)?;
            tx.commit()?;
            version = 3;
        }

        if version < 4 {
            let tx = self.conn.transaction()?;
            tx.execute_batch(
                "ALTER TABLE movimientos ADD COLUMN tipo TEXT NOT NULL DEFAULT 'operativo';",
            )?;

            // Clasificar automáticamente movimientos ya importados (inversiones, préstamos, traspasos).
            {
                let mut sel = tx.prepare("SELECT id, concepto FROM movimientos")?;
                let filas: Vec<(i64, String)> = sel
                    .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                    .collect::<Result<_, _>>()?;

                let mut upd = tx.prepare("UPDATE movimientos SET tipo = ?1 WHERE id = ?2")?;
                for (id, concepto) in filas {
                    let tipo = inferir_tipo_movimiento(&concepto);
                    if tipo != TipoMovimiento::Operativo {
                        upd.execute(params![tipo.codigo(), id])?;
                    }
                }
            }

            tx.pragma_update(None, "user_version", 4)?;
            tx.commit()?;
            version = 4;
        }

        if version < 5 {
            // Distingue lo que el usuario fijó a mano de lo que clasificó el programa,
            // para que la clasificación automática nunca pise una decisión suya.
            let tx = self.conn.transaction()?;
            tx.execute_batch(
                "ALTER TABLE movimientos ADD COLUMN tipo_manual INTEGER NOT NULL DEFAULT 0;",
            )?;
            tx.pragma_update(None, "user_version", 5)?;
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
                 (banco, cuenta, fecha, importe_centimos, comision_centimos, divisa, concepto, categoria, tipo, huella)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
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
                    mov.categoria,
                    mov.tipo.codigo(),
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

    /// Lista movimientos aplicando filtros opcionales por banco, fechas y categoría,
    /// ordenados de más reciente a más antiguo.
    pub fn listar_movimientos(
        &self,
        filtro: &FiltroMovimientos,
    ) -> Result<Vec<MovimientoPersistido>, rusqlite::Error> {
        let banco_cod = filtro.banco.map(Banco::codigo);
        let desde_str = filtro.desde.map(|d| d.format("%Y-%m-%d").to_string());
        let hasta_str = filtro.hasta.map(|d| d.format("%Y-%m-%d").to_string());
        let categoria_filtro = filtro.categoria.as_deref();
        let tipo_cod = filtro.tipo.map(TipoMovimiento::codigo);

        let mut stmt = self.conn.prepare(
            "SELECT id, banco, cuenta, fecha, importe_centimos, comision_centimos, divisa, concepto, categoria, tipo, huella
             FROM movimientos
             WHERE (?1 IS NULL OR banco = ?1)
               AND (?2 IS NULL OR fecha >= ?2)
               AND (?3 IS NULL OR fecha <= ?3)
               AND (?4 IS NULL OR categoria = ?4)
               AND (?5 IS NULL OR tipo = ?5)
             ORDER BY fecha DESC, id DESC",
        )?;

        let filas = stmt.query_map(
            params![banco_cod, desde_str, hasta_str, categoria_filtro, tipo_cod],
            Self::mapear_movimiento,
        )?;

        let mut movimientos = Vec::new();
        for fila in filas {
            movimientos.push(fila?);
        }
        Ok(movimientos)
    }

    /// Lista todas las reglas ordenadas por prioridad descendente y longitud de patrón.
    pub fn listar_reglas(&self) -> Result<Vec<ReglaPersistida>, rusqlite::Error> {
        let mut stmt = self.conn.prepare(
            "SELECT id, patron, categoria, prioridad
             FROM reglas
             ORDER BY prioridad DESC, length(patron) DESC, id ASC",
        )?;

        let filas = stmt.query_map([], |row| {
            Ok(ReglaPersistida {
                id: row.get(0)?,
                patron: row.get(1)?,
                categoria: row.get(2)?,
                prioridad: row.get(3)?,
            })
        })?;

        let mut reglas = Vec::new();
        for fila in filas {
            reglas.push(fila?);
        }
        Ok(reglas)
    }

    /// Crea o actualiza una regla y la aplica retroactivamente a los movimientos
    /// que todavía no tienen categoría (`categoria IS NULL`).
    pub fn guardar_regla(
        &mut self,
        patron: &str,
        categoria: &str,
        prioridad: i32,
    ) -> Result<(ReglaPersistida, usize), rusqlite::Error> {
        let patron_norm = normalizar_concepto(patron);
        let categoria_limpia = categoria.trim().to_string();

        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO reglas (patron, categoria, prioridad)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(patron) DO UPDATE SET
               categoria = excluded.categoria,
               prioridad = excluded.prioridad",
            params![patron_norm, categoria_limpia, prioridad],
        )?;

        let regla = tx.query_row(
            "SELECT id, patron, categoria, prioridad FROM reglas WHERE patron = ?1",
            params![patron_norm],
            |row| {
                Ok(ReglaPersistida {
                    id: row.get(0)?,
                    patron: row.get(1)?,
                    categoria: row.get(2)?,
                    prioridad: row.get(3)?,
                })
            },
        )?;

        let actualizados = {
            let mut sel =
                tx.prepare("SELECT id, concepto FROM movimientos WHERE categoria IS NULL")?;
            let pendientes: Vec<(i64, String)> = sel
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                .collect::<Result<_, _>>()?;

            let regla_dom = [regla.como_regla()];
            let mut upd = tx.prepare("UPDATE movimientos SET categoria = ?1 WHERE id = ?2")?;
            let mut n = 0usize;
            for (id, concepto) in pendientes {
                if let Some(cat) = categorizar_concepto(&concepto, &regla_dom) {
                    upd.execute(params![cat, id])?;
                    n += 1;
                }
            }
            n
        };

        tx.commit()?;
        Ok((regla, actualizados))
    }

    /// Corrige manualmente la categoría de un movimiento por `id`.
    /// Si `recordar` es `true`, persiste además una regla de alta prioridad para
    /// su concepto normalizado de modo que futuras importaciones la hereden.
    pub fn corregir_categoria_movimiento(
        &mut self,
        id: i64,
        categoria: &str,
        recordar: bool,
    ) -> Result<Option<MovimientoPersistido>, rusqlite::Error> {
        let categoria_limpia = categoria.trim().to_string();
        let tx = self.conn.transaction()?;

        let concepto: Option<String> = tx
            .query_row(
                "SELECT concepto FROM movimientos WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )
            .optional()?;

        let Some(concepto) = concepto else {
            return Ok(None);
        };

        tx.execute(
            "UPDATE movimientos SET categoria = ?1 WHERE id = ?2",
            params![categoria_limpia, id],
        )?;

        if recordar {
            let patron = normalizar_concepto(&concepto);
            if !patron.is_empty() {
                tx.execute(
                    "INSERT INTO reglas (patron, categoria, prioridad)
                     VALUES (?1, ?2, ?3)
                     ON CONFLICT(patron) DO UPDATE SET
                       categoria = excluded.categoria,
                       prioridad = excluded.prioridad",
                    params![patron, categoria_limpia, PRIORIDAD_CORRECCION_MANUAL],
                )?;
            }
        }

        let actualizado = tx.query_row(
            "SELECT id, banco, cuenta, fecha, importe_centimos, comision_centimos, divisa, concepto, categoria, tipo, huella
             FROM movimientos WHERE id = ?1",
            params![id],
            Self::mapear_movimiento,
        )?;

        tx.commit()?;
        Ok(Some(actualizado))
    }

    /// Reclasifica el tipo financiero de un movimiento por `id`.
    pub fn actualizar_tipo_movimiento(
        &mut self,
        id: i64,
        tipo: TipoMovimiento,
    ) -> Result<Option<MovimientoPersistido>, rusqlite::Error> {
        let filas = self.conn.execute(
            "UPDATE movimientos SET tipo = ?1, tipo_manual = 1 WHERE id = ?2",
            params![tipo.codigo(), id],
        )?;
        if filas == 0 {
            return Ok(None);
        }

        self.conn
            .query_row(
                "SELECT id, banco, cuenta, fecha, importe_centimos, comision_centimos, divisa, concepto, categoria, tipo, huella
                 FROM movimientos WHERE id = ?1",
                params![id],
                Self::mapear_movimiento,
            )
            .optional()
    }

    /// Marca como `Traspaso` los dos extremos de cada traspaso entre cuentas propias.
    ///
    /// Se ejecuta sobre **toda** la base y no solo sobre el lote recién importado: la
    /// salida y la entrada suelen venir de extractos importados en días distintos.
    /// Solo considera movimientos `operativo` no fijados a mano, y es idempotente.
    /// Devuelve cuántos movimientos cambiaron de tipo.
    pub fn reclasificar_traspasos(&mut self) -> Result<usize, rusqlite::Error> {
        let tx = self.conn.transaction()?;

        let candidatos: Vec<Candidato> = {
            let mut stmt = tx.prepare(
                "SELECT id, banco, cuenta, fecha, importe_centimos, divisa
                 FROM movimientos
                 WHERE tipo = 'operativo' AND tipo_manual = 0",
            )?;
            let filas = stmt.query_map([], |row| {
                let banco_txt: String = row.get(1)?;
                let fecha_txt: String = row.get(3)?;
                Ok((
                    row.get::<_, i64>(0)?,
                    banco_txt,
                    row.get::<_, String>(2)?,
                    fecha_txt,
                    row.get::<_, i64>(4)?,
                    row.get::<_, String>(5)?,
                ))
            })?;

            let mut candidatos = Vec::new();
            for fila in filas {
                let (id, banco_txt, cuenta, fecha_txt, centimos, divisa) = fila?;
                // Una fila ilegible no debe abortar la clasificación del resto.
                let (Some(banco), Ok(fecha)) = (
                    Banco::desde_codigo(&banco_txt),
                    NaiveDate::parse_from_str(&fecha_txt, "%Y-%m-%d"),
                ) else {
                    continue;
                };
                candidatos.push(Candidato {
                    id,
                    banco,
                    cuenta,
                    fecha,
                    importe: Dinero::desde_centimos(centimos),
                    divisa,
                });
            }
            candidatos
        };

        let mut cambiados = 0usize;
        {
            let mut upd = tx.prepare("UPDATE movimientos SET tipo = ?1 WHERE id = ?2")?;
            for (a, b) in emparejar_traspasos(&candidatos) {
                for id in [a, b] {
                    cambiados += upd.execute(params![TipoMovimiento::Traspaso.codigo(), id])?;
                }
            }
        }

        tx.commit()?;
        Ok(cambiados)
    }

    /// Lista todas las metas guardadas ordenadas por fecha objetivo ascendente.
    pub fn listar_metas(&self) -> Result<Vec<MetaPersistida>, rusqlite::Error> {
        let mut stmt = self.conn.prepare(
            "SELECT id, nombre, objetivo_centimos, ahorrado_centimos, divisa, fecha_objetivo
             FROM metas
             ORDER BY fecha_objetivo ASC, id ASC",
        )?;

        let filas = stmt.query_map([], Self::mapear_meta)?;
        let mut metas = Vec::new();
        for fila in filas {
            metas.push(fila?);
        }
        Ok(metas)
    }

    /// Crea o actualiza una meta por `nombre` (upsert).
    pub fn guardar_meta(&mut self, meta: &Meta) -> Result<MetaPersistida, rusqlite::Error> {
        let nombre = meta.nombre.trim().to_string();
        let divisa = meta.divisa.trim().to_ascii_uppercase();
        let fecha_str = meta.fecha_objetivo.format("%Y-%m-%d").to_string();

        self.conn.execute(
            "INSERT INTO metas (nombre, objetivo_centimos, ahorrado_centimos, divisa, fecha_objetivo)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(nombre) DO UPDATE SET
               objetivo_centimos = excluded.objetivo_centimos,
               ahorrado_centimos = excluded.ahorrado_centimos,
               divisa = excluded.divisa,
               fecha_objetivo = excluded.fecha_objetivo",
            params![
                nombre,
                meta.objetivo.centimos(),
                meta.ahorrado.centimos(),
                divisa,
                fecha_str
            ],
        )?;

        self.conn.query_row(
            "SELECT id, nombre, objetivo_centimos, ahorrado_centimos, divisa, fecha_objetivo
             FROM metas WHERE nombre = ?1",
            params![nombre],
            Self::mapear_meta,
        )
    }

    /// Genera una copia de seguridad consistente y compacta usando `VACUUM INTO`,
    /// segura incluso en modo WAL sin depender de los ficheros `-wal`/`-shm`.
    pub fn copiar_seguridad(&self, destino: &Path) -> Result<(), rusqlite::Error> {
        let ruta_txt = destino.to_str().ok_or_else(|| {
            rusqlite::Error::InvalidParameterName("ruta de destino no UTF-8".to_string())
        })?;
        self.conn.execute("VACUUM INTO ?1", params![ruta_txt])?;
        Ok(())
    }

    fn mapear_meta(row: &rusqlite::Row<'_>) -> Result<MetaPersistida, rusqlite::Error> {
        let fecha_txt: String = row.get(5)?;
        let fecha_objetivo = NaiveDate::parse_from_str(&fecha_txt, "%Y-%m-%d").map_err(|err| {
            rusqlite::Error::FromSqlConversionFailure(5, rusqlite::types::Type::Text, Box::new(err))
        })?;

        Ok(MetaPersistida {
            id: row.get(0)?,
            meta: Meta {
                nombre: row.get(1)?,
                objetivo: Dinero::desde_centimos(row.get(2)?),
                ahorrado: Dinero::desde_centimos(row.get(3)?),
                divisa: row.get(4)?,
                fecha_objetivo,
            },
        })
    }

    fn mapear_movimiento(row: &rusqlite::Row<'_>) -> Result<MovimientoPersistido, rusqlite::Error> {
        let banco_txt: String = row.get(1)?;
        let banco = Banco::desde_codigo(&banco_txt).ok_or_else(|| {
            rusqlite::Error::FromSqlConversionFailure(
                1,
                rusqlite::types::Type::Text,
                format!("banco desconocido: {banco_txt}").into(),
            )
        })?;

        let fecha_txt: String = row.get(3)?;
        let fecha = NaiveDate::parse_from_str(&fecha_txt, "%Y-%m-%d").map_err(|err| {
            rusqlite::Error::FromSqlConversionFailure(3, rusqlite::types::Type::Text, Box::new(err))
        })?;

        let tipo_txt: String = row.get(9)?;
        let tipo = TipoMovimiento::desde_codigo(&tipo_txt).unwrap_or(TipoMovimiento::Operativo);

        Ok(MovimientoPersistido {
            id: row.get(0)?,
            movimiento: Movimiento {
                banco,
                cuenta: row.get(2)?,
                fecha,
                importe: Dinero::desde_centimos(row.get(4)?),
                comision: Dinero::desde_centimos(row.get(5)?),
                divisa: row.get(6)?,
                concepto: row.get(7)?,
                categoria: row.get(8)?,
                tipo,
                huella: row.get(10)?,
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mov(
        banco: Banco,
        fecha: (i32, u32, u32),
        centimos: i64,
        concepto: &str,
        huella: &str,
    ) -> Movimiento {
        Movimiento {
            banco,
            cuenta: "Principal".to_string(),
            fecha: NaiveDate::from_ymd_opt(fecha.0, fecha.1, fecha.2).expect("fecha válida"),
            importe: Dinero::desde_centimos(centimos),
            comision: Dinero::CERO,
            divisa: "EUR".to_string(),
            concepto: concepto.to_string(),
            categoria: None,
            tipo: TipoMovimiento::Operativo,
            huella: huella.to_string(),
        }
    }

    #[test]
    fn reclasifica_traspasos_emparejados_y_respeta_lo_manual() {
        let mut almacen = Almacen::en_memoria().expect("almacen en memoria");
        almacen
            .insertar_movimientos(&[
                mov(Banco::Bbva, (2026, 12, 10), -50_000, "Envio ahorro", "h1"),
                mov(
                    Banco::TradeRepublic,
                    (2026, 12, 12),
                    50_000,
                    "Deposito",
                    "h2",
                ),
                mov(Banco::Bbva, (2026, 12, 11), -1_200, "Cafeteria", "h3"),
                // Pareja que el usuario clasificará a mano como operativa.
                mov(Banco::Bbva, (2026, 12, 20), -7_000, "Pago amigo", "h4"),
                mov(Banco::Revolut, (2026, 12, 20), 7_000, "Devolucion", "h5"),
            ])
            .expect("inserción");

        let todos = almacen
            .listar_movimientos(&FiltroMovimientos::default())
            .expect("listar");
        let id_de = |huella: &str| {
            todos
                .iter()
                .find(|m| m.movimiento.huella == huella)
                .expect("movimiento")
                .id
        };
        almacen
            .actualizar_tipo_movimiento(id_de("h4"), TipoMovimiento::Operativo)
            .expect("reclasificar a mano");

        assert_eq!(almacen.reclasificar_traspasos().expect("reclasificar"), 2);
        // Idempotente: una segunda pasada no cambia nada.
        assert_eq!(almacen.reclasificar_traspasos().expect("reclasificar"), 0);

        let tipo = |huella: &str| {
            almacen
                .listar_movimientos(&FiltroMovimientos::default())
                .expect("listar")
                .into_iter()
                .find(|m| m.movimiento.huella == huella)
                .expect("movimiento")
                .movimiento
                .tipo
        };
        assert_eq!(tipo("h1"), TipoMovimiento::Traspaso);
        assert_eq!(tipo("h2"), TipoMovimiento::Traspaso);
        assert_eq!(tipo("h3"), TipoMovimiento::Operativo);
        assert_eq!(tipo("h4"), TipoMovimiento::Operativo);
        assert_eq!(tipo("h5"), TipoMovimiento::Operativo);
    }

    #[test]
    fn inserta_deduplica_y_filtra_por_banco_fechas_y_categoria() {
        let mut almacen = Almacen::en_memoria().expect("almacen en memoria");
        let lote = vec![
            mov(Banco::Bbva, (2026, 1, 5), 240_000, "Nomina Ejemplo", "h1"),
            mov(
                Banco::Revolut,
                (2026, 1, 20),
                -1_500,
                "Gimnasio Local",
                "h2",
            ),
            mov(
                Banco::TradeRepublic,
                (2026, 2, 2),
                1_845,
                "Interes mensual",
                "h3",
            ),
        ];

        assert_eq!(
            almacen
                .insertar_movimientos(&lote)
                .expect("primera inserción"),
            (3, 0)
        );
        assert_eq!(
            almacen
                .insertar_movimientos(&lote)
                .expect("segunda inserción"),
            (0, 3)
        );

        // Regla nueva debe aplicarse retroactivamente a movimientos sin categoría
        let (_, actualizados) = almacen
            .guardar_regla("gimnasio", "Deporte", 10)
            .expect("guardar regla");
        assert_eq!(actualizados, 1);

        let deporte = almacen
            .listar_movimientos(&FiltroMovimientos {
                categoria: Some("Deporte".to_string()),
                ..Default::default()
            })
            .expect("filtrar por categoría");
        assert_eq!(deporte.len(), 1);
        assert_eq!(deporte[0].movimiento.huella, "h2");

        // Corrección manual con recordar=true crea regla de alta prioridad
        let corregido = almacen
            .corregir_categoria_movimiento(deporte[0].id, "Salud", true)
            .expect("corregir categoría")
            .expect("movimiento existente");
        assert_eq!(corregido.movimiento.categoria.as_deref(), Some("Salud"));

        let reglas = almacen.listar_reglas().expect("listar reglas");
        assert_eq!(reglas[0].patron, "gimnasio local");
        assert_eq!(reglas[0].categoria, "Salud");
        assert_eq!(reglas[0].prioridad, PRIORIDAD_CORRECCION_MANUAL);

        // Copia de seguridad consistente en /tmp y verificación de integridad
        let ruta_backup =
            std::env::temp_dir().join(format!("finanzas-test-backup-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&ruta_backup);
        almacen
            .copiar_seguridad(&ruta_backup)
            .expect("crear copia de seguridad");

        let restaurado = Almacen::abrir(&ruta_backup).expect("abrir copia de seguridad");
        let movs_backup = restaurado
            .listar_movimientos(&FiltroMovimientos::default())
            .expect("leer movimientos del backup");
        assert_eq!(movs_backup.len(), 3);
        let _ = std::fs::remove_file(&ruta_backup);
    }
}
