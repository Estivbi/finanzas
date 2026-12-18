//! Persistencia local en SQLite usando `rusqlite`.
//!
//! Las migraciones de esquema se versionan con `PRAGMA user_version` para evitar
//! dependencias externas de migración. La deduplicación al importar es atómica
//! gracias a la restricción `UNIQUE(huella)` + `INSERT OR IGNORE`.

use std::collections::HashSet;
use std::path::Path;

use chrono::{Datelike, NaiveDate};
use nucleo::importadores::normalizar_concepto;
use nucleo::metas::Meta;
use nucleo::modelo::{Banco, Dinero, Movimiento, TipoMovimiento};
use nucleo::recurrentes::{
    CATEGORIA_NOMINA, CATEGORIA_RECIBOS, analizar_recurrentes, categoria_por_recurrencia,
    claves_recurrentes,
};
use nucleo::reglas::{
    PRIORIDAD_CORRECCION_MANUAL, PatronTipo, ReglaCategoria, categorizar_concepto, clasificar_tipo,
    patrones_tipo_por_defecto, reglas_por_defecto,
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
    /// Su `fecha` es la **efectiva**: la del banco, o el último día del mes imputado.
    #[serde(flatten)]
    pub movimiento: Movimiento,
    /// Fecha real del extracto; no cambia nunca, de ella depende la deduplicación.
    pub fecha_banco: NaiveDate,
    /// Mes (`AAAA-MM`) al que el usuario ha movido el movimiento, si lo hizo.
    pub mes_imputado: Option<String>,
}

/// Fecha con la que cuenta un movimiento en resúmenes y filtros: la del banco, o el
/// último día del mes imputado. Se calcula en SQL para que los filtros de periodo y los
/// datos que reciben los cálculos usen exactamente la misma fecha. El último día (y no
/// el mismo día del mes) mantiene a ~30 días las series mensuales como la nómina.
const FECHA_EFECTIVA: &str = "COALESCE(CASE WHEN mes_imputado IS NULL THEN NULL \
     ELSE date(mes_imputado || '-01', '+1 month', '-1 day') END, fecha)";

/// Columnas que lee `mapear_movimiento`; `fecha` ya es la efectiva.
fn columnas_movimiento() -> String {
    format!(
        "id, banco, cuenta, {FECHA_EFECTIVA} AS fecha, importe_centimos, comision_centimos, \
         divisa, concepto, categoria, tipo, huella, fecha AS fecha_banco, mes_imputado"
    )
}

/// Regla de categorización persistida en SQLite.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReglaPersistida {
    pub id: i64,
    pub patron: String,
    pub categoria: String,
    pub prioridad: i32,
}

/// Patrón de tipo persistido (texto → traspaso, inversión…), editable por el usuario.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PatronTipoPersistido {
    pub id: i64,
    #[serde(flatten)]
    pub patron: PatronTipo,
}

/// Cuántos movimientos cambió cada paso de `reclasificar_todo`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct ResumenReclasificacion {
    /// Movimientos cuyo tipo cambió (por patrón, préstamo o traspaso emparejado).
    pub tipos: usize,
    /// Categorías asignadas o cambiadas por una regla.
    pub categorias_regla: usize,
    /// Categorías `Nómina`/`Recibos` asignadas, cambiadas o retiradas por recurrencia.
    pub categorias_recurrentes: usize,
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
                let mut sel =
                    tx.prepare("SELECT id, concepto, importe_centimos FROM movimientos")?;
                let filas: Vec<(i64, String, i64)> = sel
                    .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
                    .collect::<Result<_, _>>()?;

                let patrones = patrones_tipo_por_defecto();
                let mut upd = tx.prepare("UPDATE movimientos SET tipo = ?1 WHERE id = ?2")?;
                for (id, concepto, centimos) in filas {
                    let tipo =
                        clasificar_tipo(&concepto, Dinero::desde_centimos(centimos), &patrones);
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
            version = 5;
        }

        if version < 6 {
            // Patrones de tipo editables (antes fijos en el código) y reglas de categoría
            // nuevas para quien ya tenía la base creada. `INSERT OR IGNORE` respeta
            // cualquier regla que el usuario hubiera creado con el mismo patrón.
            let tx = self.conn.transaction()?;
            tx.execute_batch(
                "CREATE TABLE IF NOT EXISTS patrones_tipo (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    patron TEXT NOT NULL UNIQUE,
                    tipo TEXT NOT NULL
                );",
            )?;
            {
                let mut ins = tx.prepare(
                    "INSERT OR IGNORE INTO patrones_tipo (patron, tipo) VALUES (?1, ?2)",
                )?;
                for p in patrones_tipo_por_defecto() {
                    ins.execute(params![p.patron, p.tipo.codigo()])?;
                }
                let mut ins_regla = tx.prepare(
                    "INSERT OR IGNORE INTO reglas (patron, categoria, prioridad) VALUES (?1, ?2, ?3)",
                )?;
                for r in reglas_por_defecto() {
                    ins_regla.execute(params![r.patron, r.categoria, r.prioridad])?;
                }
            }
            tx.pragma_update(None, "user_version", 6)?;
            tx.commit()?;
            version = 6;
        }

        if version < 7 {
            // Mes al que el usuario ha movido un movimiento (`AAAA-MM`); NULL = su mes natural.
            let tx = self.conn.transaction()?;
            tx.execute_batch("ALTER TABLE movimientos ADD COLUMN mes_imputado TEXT;")?;
            tx.pragma_update(None, "user_version", 7)?;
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

        let sql = format!(
            "SELECT {cols}
             FROM movimientos
             WHERE (?1 IS NULL OR banco = ?1)
               AND (?2 IS NULL OR {efectiva} >= ?2)
               AND (?3 IS NULL OR {efectiva} <= ?3)
               AND (?4 IS NULL OR categoria = ?4)
               AND (?5 IS NULL OR tipo = ?5)
             ORDER BY fecha_banco DESC, id DESC",
            cols = columnas_movimiento(),
            efectiva = FECHA_EFECTIVA,
        );
        let mut stmt = self.conn.prepare(&sql)?;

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
            &format!(
                "SELECT {} FROM movimientos WHERE id = ?1",
                columnas_movimiento()
            ),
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
                &format!(
                    "SELECT {} FROM movimientos WHERE id = ?1",
                    columnas_movimiento()
                ),
                params![id],
                Self::mapear_movimiento,
            )
            .optional()
    }

    /// Fija (o quita, con `None`) el mes al que cuenta un movimiento.
    ///
    /// Imputarlo a su mismo mes bancario equivale a quitar la imputación, para que
    /// "natural" tenga una sola representación (`NULL`). Devuelve `None` si el id no existe.
    pub fn imputar_mes(
        &mut self,
        id: i64,
        mes: Option<(i32, u32)>,
    ) -> Result<Option<MovimientoPersistido>, rusqlite::Error> {
        let fecha_banco: Option<String> = self
            .conn
            .query_row(
                "SELECT fecha FROM movimientos WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )
            .optional()?;
        let Some(fecha_banco) = fecha_banco else {
            return Ok(None);
        };

        let natural = NaiveDate::parse_from_str(&fecha_banco, "%Y-%m-%d")
            .ok()
            .map(|f| (f.year(), f.month()));
        let valor = mes
            .filter(|m| Some(*m) != natural)
            .map(|(anio, mes)| format!("{anio:04}-{mes:02}"));

        self.conn.execute(
            "UPDATE movimientos SET mes_imputado = ?1 WHERE id = ?2",
            params![valor, id],
        )?;

        self.conn
            .query_row(
                &format!(
                    "SELECT {} FROM movimientos WHERE id = ?1",
                    columnas_movimiento()
                ),
                params![id],
                Self::mapear_movimiento,
            )
            .optional()
    }

    /// Lista los patrones de tipo, del más largo (más específico) al más corto.
    pub fn listar_patrones_tipo(&self) -> Result<Vec<PatronTipoPersistido>, rusqlite::Error> {
        let mut stmt = self.conn.prepare(
            "SELECT id, patron, tipo FROM patrones_tipo ORDER BY length(patron) DESC, id ASC",
        )?;
        let filas = stmt.query_map([], |row| {
            let tipo_txt: String = row.get(2)?;
            Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?, tipo_txt))
        })?;

        let mut patrones = Vec::new();
        for fila in filas {
            let (id, patron, tipo_txt) = fila?;
            // Un código de tipo desconocido (base editada a mano) se ignora sin romper el resto.
            if let Some(tipo) = TipoMovimiento::desde_codigo(&tipo_txt) {
                patrones.push(PatronTipoPersistido {
                    id,
                    patron: PatronTipo { patron, tipo },
                });
            }
        }
        Ok(patrones)
    }

    /// Crea un patrón de tipo, o cambia el tipo si el patrón ya existía.
    pub fn guardar_patron_tipo(
        &mut self,
        patron: &str,
        tipo: TipoMovimiento,
    ) -> Result<PatronTipoPersistido, rusqlite::Error> {
        let patron = normalizar_concepto(patron);
        self.conn.execute(
            "INSERT INTO patrones_tipo (patron, tipo) VALUES (?1, ?2)
             ON CONFLICT(patron) DO UPDATE SET tipo = excluded.tipo",
            params![patron, tipo.codigo()],
        )?;
        let id: i64 = self.conn.query_row(
            "SELECT id FROM patrones_tipo WHERE patron = ?1",
            params![patron],
            |row| row.get(0),
        )?;
        Ok(PatronTipoPersistido {
            id,
            patron: PatronTipo { patron, tipo },
        })
    }

    /// Borra un patrón de tipo. Devuelve `false` si no existía.
    pub fn borrar_patron_tipo(&mut self, id: i64) -> Result<bool, rusqlite::Error> {
        Ok(self
            .conn
            .execute("DELETE FROM patrones_tipo WHERE id = ?1", params![id])?
            > 0)
    }

    /// Recalcula tipo y categoría de **todo** lo importado con las reglas actuales.
    ///
    /// Se calcula entero en memoria y se escribe solo lo que cambia, en una única
    /// transacción; por eso es idempotente (la segunda pasada da 0 cambios). Orden:
    /// 1. Tipo por patrones y por signo de préstamo (lo fijado a mano no se toca).
    /// 2. Traspasos: emparejado de los movimientos que siguen siendo operativos.
    /// 3. Categoría por regla para lo que no tiene.
    /// 4. Categoría por recurrencia (`Nómina`/`Recibos`) para lo que siga sin ella.
    ///
    /// `Nómina` y `Recibos` se tratan como automáticas y se reevalúan en cada pasada,
    /// para que una regla nueva pueda sustituirlas. Cualquier otra categoría, venga de
    /// una regla o de una corrección manual (que crea su propia regla), se respeta.
    pub fn reclasificar_todo(&mut self) -> Result<ResumenReclasificacion, rusqlite::Error> {
        let tx = self.conn.transaction()?;

        let patrones: Vec<PatronTipo> = {
            let mut stmt = tx.prepare("SELECT patron, tipo FROM patrones_tipo")?;
            let filas = stmt.query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?;
            let mut v = Vec::new();
            for fila in filas {
                let (patron, tipo_txt) = fila?;
                if let Some(tipo) = TipoMovimiento::desde_codigo(&tipo_txt) {
                    v.push(PatronTipo { patron, tipo });
                }
            }
            v
        };
        let reglas: Vec<ReglaCategoria> = {
            let mut stmt = tx.prepare("SELECT patron, categoria, prioridad FROM reglas")?;
            let filas = stmt.query_map([], |row| {
                Ok(ReglaCategoria {
                    patron: row.get(0)?,
                    categoria: row.get(1)?,
                    prioridad: row.get(2)?,
                })
            })?;
            filas.collect::<Result<_, _>>()?
        };

        let filas: Vec<(MovimientoPersistido, bool)> = {
            let mut stmt = tx.prepare(
                // Fecha bancaria (no la efectiva): emparejar traspasos es cuestión de
                // cuándo se movió el dinero, no de a qué mes lo imputa el usuario.
                "SELECT id, banco, cuenta, fecha, importe_centimos, comision_centimos, divisa,
                        concepto, categoria, tipo, huella, fecha, mes_imputado, tipo_manual
                 FROM movimientos",
            )?;
            let filas = stmt.query_map([], |row| {
                let mov = Self::mapear_movimiento(row)?;
                let manual: i64 = row.get(13)?;
                Ok((mov, manual != 0))
            })?;
            filas.collect::<Result<_, _>>()?
        };

        // 1. Tipo por patrones.
        let mut tipo_final: Vec<TipoMovimiento> = filas
            .iter()
            .map(|(m, manual)| {
                if *manual {
                    m.movimiento.tipo
                } else {
                    clasificar_tipo(&m.movimiento.concepto, m.movimiento.importe, &patrones)
                }
            })
            .collect();

        // 2. Traspasos entre cuentas propias.
        let candidatos: Vec<Candidato> = filas
            .iter()
            .zip(&tipo_final)
            .filter(|((_, manual), tipo)| !manual && **tipo == TipoMovimiento::Operativo)
            .map(|((m, _), _)| Candidato {
                id: m.id,
                banco: m.movimiento.banco,
                cuenta: m.movimiento.cuenta.clone(),
                fecha: m.movimiento.fecha,
                importe: m.movimiento.importe,
                divisa: m.movimiento.divisa.clone(),
            })
            .collect();
        let en_pareja: HashSet<i64> = emparejar_traspasos(&candidatos)
            .into_iter()
            .flat_map(|(a, b)| [a, b])
            .collect();
        for (i, (m, manual)) in filas.iter().enumerate() {
            if !manual && en_pareja.contains(&m.id) {
                tipo_final[i] = TipoMovimiento::Traspaso;
            }
        }

        // 3. Categoría por regla (las automáticas de recurrencia se reevalúan).
        let mut cat_final: Vec<Option<String>> = filas
            .iter()
            .map(|(m, _)| match m.movimiento.categoria.as_deref() {
                Some(CATEGORIA_NOMINA | CATEGORIA_RECIBOS) | None => None,
                Some(otra) => Some(otra.to_string()),
            })
            .collect();
        let mut por_regla = vec![false; filas.len()];
        for (i, (m, _)) in filas.iter().enumerate() {
            if cat_final[i].is_none()
                && let Some(c) = categorizar_concepto(&m.movimiento.concepto, &reglas)
            {
                cat_final[i] = Some(c);
                por_regla[i] = true;
            }
        }

        // 4. Categoría por recurrencia, calculada con los tipos ya definitivos.
        let operativos: Vec<Movimiento> = filas
            .iter()
            .zip(&tipo_final)
            .filter(|(_, tipo)| **tipo == TipoMovimiento::Operativo)
            .map(|((m, _), _)| m.movimiento.clone())
            .collect();
        let claves = claves_recurrentes(&analizar_recurrentes(&operativos));
        for (i, (m, _)) in filas.iter().enumerate() {
            if cat_final[i].is_none()
                && tipo_final[i] == TipoMovimiento::Operativo
                && let Some(c) = categoria_por_recurrencia(
                    &m.movimiento.concepto,
                    &m.movimiento.divisa,
                    m.movimiento.importe,
                    &claves,
                )
            {
                cat_final[i] = Some(c.to_string());
            }
        }

        // Escritura: solo lo que cambia.
        let mut resumen = ResumenReclasificacion {
            tipos: 0,
            categorias_regla: 0,
            categorias_recurrentes: 0,
        };
        {
            let mut upd =
                tx.prepare("UPDATE movimientos SET tipo = ?1, categoria = ?2 WHERE id = ?3")?;
            for (i, (m, _)) in filas.iter().enumerate() {
                let tipo_cambia = tipo_final[i] != m.movimiento.tipo;
                let cat_cambia = cat_final[i] != m.movimiento.categoria;
                if !tipo_cambia && !cat_cambia {
                    continue;
                }
                upd.execute(params![tipo_final[i].codigo(), cat_final[i], m.id])?;
                if tipo_cambia {
                    resumen.tipos += 1;
                }
                if cat_cambia {
                    if por_regla[i] {
                        resumen.categorias_regla += 1;
                    } else {
                        // Asignada por recurrencia, o retirada porque ya no es recurrente.
                        resumen.categorias_recurrentes += 1;
                    }
                }
            }
        }

        tx.commit()?;
        Ok(resumen)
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

        let fecha_banco_txt: String = row.get(11)?;
        let fecha_banco =
            NaiveDate::parse_from_str(&fecha_banco_txt, "%Y-%m-%d").map_err(|err| {
                rusqlite::Error::FromSqlConversionFailure(
                    11,
                    rusqlite::types::Type::Text,
                    Box::new(err),
                )
            })?;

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
            fecha_banco,
            mes_imputado: row.get(12)?,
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

        assert_eq!(almacen.reclasificar_todo().expect("reclasificar").tipos, 2);
        // Idempotente: una segunda pasada no cambia nada.
        assert_eq!(almacen.reclasificar_todo().expect("reclasificar").tipos, 0);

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

    fn cat_y_tipo(almacen: &Almacen, huella: &str) -> (Option<String>, TipoMovimiento) {
        let m = almacen
            .listar_movimientos(&FiltroMovimientos::default())
            .expect("listar")
            .into_iter()
            .find(|m| m.movimiento.huella == huella)
            .expect("movimiento")
            .movimiento;
        (m.categoria, m.tipo)
    }

    #[test]
    fn reclasificar_todo_aplica_prestamos_recurrentes_y_terceros_sin_pisar_lo_manual() {
        let mut almacen = Almacen::en_memoria().expect("almacen en memoria");
        let mut lote = Vec::new();
        for (i, mes) in [10u32, 11, 12].into_iter().enumerate() {
            lote.push(mov(
                Banco::Bbva,
                (2026, mes, 28),
                240_000,
                "Pago empresa",
                &format!("n{i}"),
            ));
            lote.push(mov(
                Banco::Bbva,
                (2026, mes, 5),
                -3_000,
                "Cargo gimnasio",
                &format!("g{i}"),
            ));
        }
        lote.push(mov(
            Banco::Bbva,
            (2026, 12, 9),
            -25_000,
            "Cuota préstamo coche",
            "cuota",
        ));
        lote.push(mov(
            Banco::Bbva,
            (2026, 12, 10),
            1_000_000,
            "Abono préstamo coche",
            "abono",
        ));
        lote.push(mov(
            Banco::Bbva,
            (2026, 12, 11),
            -250,
            "Cafeteria Sol",
            "cafe",
        ));
        lote.push(mov(
            Banco::TradeRepublic,
            (2026, 12, 12),
            5_000,
            "Transferencia Incoming transfer from Alguien",
            "tercero",
        ));
        lote.push(mov(
            Banco::Bbva,
            (2026, 12, 13),
            1_000_000,
            "Ingreso hipoteca",
            "manual",
        ));
        almacen.insertar_movimientos(&lote).expect("inserción");

        // El usuario fija a mano que "manual" es operativo: no se debe tocar.
        let id_manual = almacen
            .listar_movimientos(&FiltroMovimientos::default())
            .expect("listar")
            .into_iter()
            .find(|m| m.movimiento.huella == "manual")
            .expect("movimiento")
            .id;
        almacen
            .actualizar_tipo_movimiento(id_manual, TipoMovimiento::Operativo)
            .expect("manual");

        let r = almacen.reclasificar_todo().expect("reclasificar");
        assert_eq!(r.tipos, 1); // solo "abono" pasa a Extraordinario
        assert_eq!(r.categorias_regla, 5); // cuota, abono, café, tercero y el hipoteca manual (su tipo no cambia, su categoría sí)
        assert_eq!(r.categorias_recurrentes, 6); // 3 de nómina y 3 del gimnasio

        let (cat, tipo) = cat_y_tipo(&almacen, "n0");
        assert_eq!(
            (cat.as_deref(), tipo),
            (Some("Nómina"), TipoMovimiento::Operativo)
        );
        let (cat, _) = cat_y_tipo(&almacen, "g1");
        assert_eq!(cat.as_deref(), Some("Recibos"));
        let (cat, tipo) = cat_y_tipo(&almacen, "cuota");
        assert_eq!(
            (cat.as_deref(), tipo),
            (Some("Préstamo"), TipoMovimiento::Operativo)
        );
        let (_, tipo) = cat_y_tipo(&almacen, "abono");
        assert_eq!(tipo, TipoMovimiento::Extraordinario);
        let (cat, tipo) = cat_y_tipo(&almacen, "tercero");
        assert_eq!(
            (cat.as_deref(), tipo),
            (Some("Transferencias y bizums"), TipoMovimiento::Operativo)
        );
        let (cat, _) = cat_y_tipo(&almacen, "cafe");
        assert_eq!(cat.as_deref(), Some("Restauración"));
        let (_, tipo) = cat_y_tipo(&almacen, "manual");
        assert_eq!(tipo, TipoMovimiento::Operativo);

        // Idempotente.
        let otra = almacen.reclasificar_todo().expect("segunda pasada");
        assert_eq!(
            (
                otra.tipos,
                otra.categorias_regla,
                otra.categorias_recurrentes
            ),
            (0, 0, 0)
        );

        // Una regla nueva sustituye a la categoría automática "Recibos".
        almacen
            .guardar_regla("gimnasio", "Deporte", 10)
            .expect("regla nueva");
        let r = almacen.reclasificar_todo().expect("tras regla");
        assert_eq!(r.categorias_regla, 3);
        let (cat, _) = cat_y_tipo(&almacen, "g1");
        assert_eq!(cat.as_deref(), Some("Deporte"));
    }

    #[test]
    fn patrones_de_tipo_se_pueden_listar_anadir_y_borrar() {
        let mut almacen = Almacen::en_memoria().expect("almacen en memoria");
        let iniciales = almacen.listar_patrones_tipo().expect("listar");
        assert!(iniciales.iter().any(|p| p.patron.patron == "buy trade"));

        let nuevo = almacen
            .guardar_patron_tipo("Devolucion Hacienda", TipoMovimiento::Extraordinario)
            .expect("guardar");
        assert_eq!(nuevo.patron.patron, "devolucion hacienda");
        // Mismo patrón: se actualiza el tipo, no se duplica.
        almacen
            .guardar_patron_tipo("devolucion hacienda", TipoMovimiento::Traspaso)
            .expect("actualizar");
        let tras = almacen.listar_patrones_tipo().expect("listar");
        assert_eq!(tras.len(), iniciales.len() + 1);

        assert!(almacen.borrar_patron_tipo(nuevo.id).expect("borrar"));
        assert!(!almacen.borrar_patron_tipo(nuevo.id).expect("ya borrado"));
        assert_eq!(
            almacen.listar_patrones_tipo().expect("listar").len(),
            iniciales.len()
        );
    }

    #[test]
    fn imputar_mes_mueve_el_movimiento_de_periodo_sin_tocar_la_fecha_bancaria() {
        let mut almacen = Almacen::en_memoria().expect("almacen en memoria");
        let lote = vec![
            mov(
                Banco::Bbva,
                (2026, 12, 1),
                222_395,
                "Abono de nómina",
                "nov",
            ),
            mov(Banco::Bbva, (2026, 12, 20), -1_000, "Compra", "otra"),
        ];
        almacen.insertar_movimientos(&lote).expect("inserción");
        let id = almacen
            .listar_movimientos(&FiltroMovimientos::default())
            .expect("listar")
            .into_iter()
            .find(|m| m.movimiento.huella == "nov")
            .expect("nómina")
            .id;

        let en_periodo = |almacen: &Almacen, desde: (u32, u32), hasta: (u32, u32)| -> Vec<String> {
            let filtro = FiltroMovimientos {
                desde: NaiveDate::from_ymd_opt(2026, desde.0, desde.1),
                hasta: NaiveDate::from_ymd_opt(2026, hasta.0, hasta.1),
                ..Default::default()
            };
            almacen
                .listar_movimientos(&filtro)
                .expect("listar")
                .into_iter()
                .map(|m| m.movimiento.huella)
                .collect()
        };

        // Sin imputar: cuenta en diciembre.
        assert_eq!(
            en_periodo(&almacen, (11, 1), (11, 30)),
            Vec::<String>::new()
        );

        let m = almacen
            .imputar_mes(id, Some((2026, 11)))
            .expect("imputar")
            .expect("existe");
        // Cuenta como el último día de noviembre; la fecha del banco no cambia.
        assert_eq!(
            m.movimiento.fecha,
            NaiveDate::from_ymd_opt(2026, 11, 30).expect("fecha")
        );
        assert_eq!(
            m.fecha_banco,
            NaiveDate::from_ymd_opt(2026, 12, 1).expect("fecha")
        );
        assert_eq!(m.mes_imputado.as_deref(), Some("2026-11"));

        assert_eq!(en_periodo(&almacen, (11, 1), (11, 30)), vec!["nov"]);
        assert_eq!(en_periodo(&almacen, (12, 1), (12, 31)), vec!["otra"]);

        // Reimportar el mismo extracto no duplica ni pierde la imputación.
        assert_eq!(
            almacen.insertar_movimientos(&lote).expect("reimportar"),
            (0, 2)
        );
        assert_eq!(en_periodo(&almacen, (11, 1), (11, 30)), vec!["nov"]);

        // Imputar al mismo mes del banco es quitar la imputación.
        let m = almacen
            .imputar_mes(id, Some((2026, 12)))
            .expect("imputar")
            .expect("existe");
        assert_eq!(m.mes_imputado, None);
        assert_eq!(
            m.movimiento.fecha,
            NaiveDate::from_ymd_opt(2026, 12, 1).expect("fecha")
        );

        // Quitarla explícitamente también funciona; id inexistente da `None`.
        almacen.imputar_mes(id, Some((2026, 11))).expect("imputar");
        let m = almacen
            .imputar_mes(id, None)
            .expect("quitar")
            .expect("existe");
        assert_eq!(m.mes_imputado, None);
        assert!(
            almacen
                .imputar_mes(9_999, Some((2026, 11)))
                .expect("sin id")
                .is_none()
        );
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
