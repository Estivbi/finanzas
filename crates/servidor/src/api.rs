//! Endpoints JSON mínimos sobre Axum.
//!
//! Capa fina sin lógica de negocio: delega el parseo, la categorización y los
//! resúmenes en `nucleo` y la persistencia en `almacen`. Los logs solo registran
//! rutas, IDs y recuentos, nunca importes, conceptos ni datos bancarios.

use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{delete, get, patch, post};
use axum::{Json, Router};
use chrono::{DateTime, NaiveDate};
use nucleo::contexto_ia::construir_contexto_financiero;
use nucleo::importadores::Importador;
use nucleo::importadores::bbva::ImportadorBbva;
use nucleo::importadores::generico::{ConfigCsvGenerico, ImportadorGenerico};
use nucleo::importadores::revolut::ImportadorRevolut;
use nucleo::importadores::trade_republic::ImportadorTradeRepublic;
use nucleo::metas::{Meta, ProyeccionMeta, ahorro_mensual_medio, proyectar_meta};
use nucleo::modelo::{Banco, Dinero, ErrorFila, TipoMovimiento};
use nucleo::recurrentes::{AnalisisRecurrentes, analizar_recurrentes};
use nucleo::reglas::{PRIORIDAD_USUARIO, PatronTipo, aplicar_reglas};
use nucleo::resumen::{CapacidadMensual, Resumen, calcular_capacidad_mensual, calcular_resumen};
use nucleo::sugerencias::{Sugerencia, generar_sugerencias};
use serde::{Deserialize, Serialize};

use crate::almacen::{
    Almacen, FiltroMovimientos, MetaPersistida, MovimientoPersistido, PatronTipoPersistido,
    ReglaPersistida, ResumenReclasificacion,
};
use crate::estaticos;
use crate::llm::{ConfigLlm, EstadoLlm, MensajeChat, conversar, estado_desactivado};

struct EstadoApp {
    almacen: Mutex<Almacen>,
    llm: Option<ConfigLlm>,
}

type Estado = Arc<EstadoApp>;
type ErrorHttp = (StatusCode, Json<ErrorApi>);

#[derive(Debug, Serialize)]
struct ErrorApi {
    error: String,
}

#[derive(Deserialize)]
struct QueryImportar {
    banco: Banco,
    cuenta: Option<String>,
    col_fecha: Option<String>,
    col_concepto: Option<String>,
    col_importe: Option<String>,
    col_divisa: Option<String>,
    divisa: Option<String>,
}

#[cfg(test)]
impl QueryImportar {
    fn solo_banco(banco: Banco) -> Self {
        Self {
            banco,
            cuenta: None,
            col_fecha: None,
            col_concepto: None,
            col_importe: None,
            col_divisa: None,
            divisa: None,
        }
    }
}

#[derive(Serialize)]
struct RespuestaImportar {
    importados: usize,
    duplicados: usize,
    omitidos: usize,
    errores: Vec<ErrorFila>,
}

#[derive(Deserialize)]
struct QueryMovimientos {
    banco: Option<Banco>,
    desde: Option<NaiveDate>,
    hasta: Option<NaiveDate>,
    categoria: Option<String>,
    tipo: Option<TipoMovimiento>,
}

#[derive(Deserialize)]
struct QueryResumen {
    desde: Option<NaiveDate>,
    hasta: Option<NaiveDate>,
    fecha: Option<NaiveDate>,
}

#[derive(Serialize)]
struct RespuestaResumen {
    #[serde(flatten)]
    resumen: Resumen,
    capacidad_mensual: Vec<CapacidadMensual>,
}

#[derive(Deserialize)]
struct CuerpoActualizarTipo {
    tipo: TipoMovimiento,
}

#[derive(Deserialize)]
struct CuerpoImputarMes {
    /// `AAAA-MM`, o `null` para quitar la imputación.
    mes: Option<String>,
}

/// Interpreta `AAAA-MM` con año de 4 cifras y mes 1-12; cualquier otra cosa es `None`.
fn parsear_mes(texto: &str) -> Option<(i32, u32)> {
    let (anio, mes) = texto.split_once('-')?;
    if anio.len() != 4 || mes.len() != 2 {
        return None;
    }
    let anio: i32 = anio.parse().ok()?;
    let mes: u32 = mes.parse().ok()?;
    (1..=12).contains(&mes).then_some((anio, mes))
}

#[derive(Deserialize)]
struct CuerpoPatronTipo {
    patron: String,
    tipo: TipoMovimiento,
}

#[derive(Deserialize)]
struct CuerpoNuevaRegla {
    patron: String,
    categoria: String,
    #[serde(default = "prioridad_usuario_defecto")]
    prioridad: i32,
}

fn prioridad_usuario_defecto() -> i32 {
    PRIORIDAD_USUARIO
}

#[derive(Serialize)]
struct RespuestaRegla {
    regla: ReglaPersistida,
    movimientos_actualizados: usize,
}

#[derive(Deserialize)]
struct CuerpoCorregirCategoria {
    categoria: String,
    #[serde(default = "recordar_por_defecto")]
    recordar: bool,
}

fn recordar_por_defecto() -> bool {
    true
}

#[derive(Deserialize)]
struct QueryMetas {
    fecha: Option<NaiveDate>,
}

#[derive(Deserialize)]
struct CuerpoMeta {
    nombre: String,
    objetivo: Dinero,
    #[serde(default)]
    ahorrado: Dinero,
    #[serde(default = "divisa_por_defecto")]
    divisa: String,
    fecha_objetivo: NaiveDate,
}

fn divisa_por_defecto() -> String {
    "EUR".to_string()
}

#[derive(Serialize)]
struct MetaConProyeccion {
    #[serde(flatten)]
    meta: MetaPersistida,
    proyeccion: ProyeccionMeta,
}

fn fecha_hoy_utc() -> NaiveDate {
    let segs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    DateTime::from_timestamp(segs, 0)
        .map(|dt| dt.date_naive())
        .unwrap_or(NaiveDate::MIN)
}

fn error_interno(mensaje: impl Into<String>) -> ErrorHttp {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(ErrorApi {
            error: mensaje.into(),
        }),
    )
}

fn error_peticion(mensaje: impl Into<String>) -> ErrorHttp {
    (
        StatusCode::BAD_REQUEST,
        Json(ErrorApi {
            error: mensaje.into(),
        }),
    )
}

#[derive(Deserialize)]
struct CuerpoChat {
    mensaje: String,
    #[serde(default)]
    historial: Vec<MensajeChat>,
}

#[derive(Debug, Serialize)]
struct RespuestaChat {
    respuesta: String,
    /// Cálculos deterministas de `nucleo` usados como base de la respuesta.
    herramientas: Vec<String>,
}

/// Construye el router HTTP con los endpoints locales (sin CORS).
pub fn router(almacen: Almacen, llm: Option<ConfigLlm>) -> Router {
    let estado: Estado = Arc::new(EstadoApp {
        almacen: Mutex::new(almacen),
        llm,
    });

    Router::new()
        .route(
            "/importar",
            post(importar).layer(DefaultBodyLimit::max(10 * 1024 * 1024)),
        )
        .route("/movimientos", get(listar_movimientos))
        .route("/movimientos/{id}/categoria", patch(corregir_categoria))
        .route("/movimientos/{id}/tipo", patch(actualizar_tipo))
        .route("/movimientos/{id}/mes", patch(imputar_mes))
        .route("/resumen", get(obtener_resumen))
        .route("/reglas", get(listar_reglas).post(crear_regla))
        .route(
            "/patrones-tipo",
            get(listar_patrones_tipo).post(guardar_patron_tipo),
        )
        .route("/patrones-tipo/{id}", delete(borrar_patron_tipo))
        .route("/reclasificar", post(reclasificar))
        .route("/recurrentes", get(obtener_recurrentes))
        .route("/metas", get(listar_metas).post(guardar_meta))
        .route("/sugerencias", get(obtener_sugerencias))
        .route("/asistente/estado", get(estado_asistente))
        .route("/asistente/chat", post(chat_asistente))
        .fallback(estaticos::servir_estatico)
        .with_state(estado)
}

async fn importar(
    State(estado): State<Estado>,
    Query(query): Query<QueryImportar>,
    cuerpo: Bytes,
) -> Result<Json<RespuestaImportar>, ErrorHttp> {
    let mut resultado = match query.banco {
        Banco::Revolut => ImportadorRevolut.importar(cuerpo.as_ref()),
        Banco::Bbva => ImportadorBbva.importar(cuerpo.as_ref()),
        Banco::TradeRepublic => ImportadorTradeRepublic.importar(cuerpo.as_ref()),
        Banco::Otro => {
            let col_fecha = query
                .col_fecha
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| error_peticion("falta el parámetro col_fecha para CSV genérico"))?;
            let col_concepto = query
                .col_concepto
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| {
                    error_peticion("falta el parámetro col_concepto para CSV genérico")
                })?;
            let col_importe = query
                .col_importe
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| {
                    error_peticion("falta el parámetro col_importe para CSV genérico")
                })?;

            let cfg = ConfigCsvGenerico {
                cuenta: query.cuenta.unwrap_or_else(|| "Otro banco".to_string()),
                col_fecha,
                col_concepto,
                col_importe,
                col_divisa: query.col_divisa.filter(|s| !s.trim().is_empty()),
                divisa_defecto: query.divisa.unwrap_or_else(|| "EUR".to_string()),
                delimitador: None,
            };
            ImportadorGenerico::nuevo(cfg).importar(cuerpo.as_ref())
        }
    };

    let (importados, duplicados) = {
        let mut almacen = estado
            .almacen
            .lock()
            .map_err(|_| error_interno("error interno al acceder a la base de datos"))?;
        let reglas: Vec<_> = almacen
            .listar_reglas()
            .map_err(|_| error_interno("no se pudieron leer las reglas de categorización"))?
            .iter()
            .map(ReglaPersistida::como_regla)
            .collect();
        let patrones: Vec<PatronTipo> = almacen
            .listar_patrones_tipo()
            .map_err(|_| error_interno("no se pudieron leer los patrones de tipo"))?
            .into_iter()
            .map(|p| p.patron)
            .collect();
        aplicar_reglas(&mut resultado.movimientos, &reglas, &patrones);

        let conteo = almacen
            .insertar_movimientos(&resultado.movimientos)
            .map_err(|_| error_interno("no se pudieron guardar los movimientos"))?;

        // Se ejecuta aunque no haya movimientos nuevos: reimportar sirve para aplicar
        // la detección a datos que ya estaban en la base.
        let cambios = almacen
            .reclasificar_todo()
            .map_err(|_| error_interno("no se pudo reclasificar tras importar"))?;
        eprintln!(
            "POST /importar reclasificados tipos={} cat_regla={} cat_recurrentes={}",
            cambios.tipos, cambios.categorias_regla, cambios.categorias_recurrentes
        );
        conteo
    };

    let cab_hex: Vec<String> = cuerpo.iter().take(8).map(|b| format!("{b:02x}")).collect();
    eprintln!(
        "POST /importar banco={} bytes={} magic=[{}] importados={} duplicados={} omitidos={} errores={}",
        query.banco,
        cuerpo.len(),
        cab_hex.join(" "),
        importados,
        duplicados,
        resultado.omitidos,
        resultado.errores.len()
    );
    for err in &resultado.errores {
        eprintln!("  error: {err}");
    }

    Ok(Json(RespuestaImportar {
        importados,
        duplicados,
        omitidos: resultado.omitidos,
        errores: resultado.errores,
    }))
}

async fn listar_movimientos(
    State(estado): State<Estado>,
    Query(query): Query<QueryMovimientos>,
) -> Result<Json<Vec<MovimientoPersistido>>, ErrorHttp> {
    let filtro = FiltroMovimientos {
        banco: query.banco,
        desde: query.desde,
        hasta: query.hasta,
        categoria: query.categoria,
        tipo: query.tipo,
    };

    let movimientos = {
        let almacen = estado
            .almacen
            .lock()
            .map_err(|_| error_interno("error interno al acceder a la base de datos"))?;
        almacen
            .listar_movimientos(&filtro)
            .map_err(|_| error_interno("no se pudieron consultar los movimientos"))?
    };

    eprintln!("GET /movimientos total={}", movimientos.len());
    Ok(Json(movimientos))
}

async fn obtener_resumen(
    State(estado): State<Estado>,
    Query(query): Query<QueryResumen>,
) -> Result<Json<RespuestaResumen>, ErrorHttp> {
    let hoy = query.fecha.unwrap_or_else(fecha_hoy_utc);
    let filtro = FiltroMovimientos {
        banco: None,
        desde: query.desde,
        hasta: query.hasta,
        categoria: None,
        tipo: None,
    };

    let (persistidos, metas_pers) = {
        let almacen = estado
            .almacen
            .lock()
            .map_err(|_| error_interno("error interno al acceder a la base de datos"))?;
        let movs = almacen
            .listar_movimientos(&filtro)
            .map_err(|_| error_interno("no se pudo calcular el resumen"))?;
        let metas = almacen
            .listar_metas()
            .map_err(|_| error_interno("no se pudieron consultar las metas"))?;
        (movs, metas)
    };

    let movimientos: Vec<_> = persistidos.into_iter().map(|m| m.movimiento).collect();
    let metas: Vec<_> = metas_pers.into_iter().map(|m| m.meta).collect();
    let resumen = calcular_resumen(&movimientos);
    let capacidad_mensual = calcular_capacidad_mensual(&movimientos, &metas, hoy);

    eprintln!(
        "GET /resumen movimientos={} operativos={}",
        resumen.total_movimientos, resumen.movimientos_operativos
    );
    Ok(Json(RespuestaResumen {
        resumen,
        capacidad_mensual,
    }))
}

async fn actualizar_tipo(
    State(estado): State<Estado>,
    Path(id): Path<i64>,
    Json(cuerpo): Json<CuerpoActualizarTipo>,
) -> Result<Json<MovimientoPersistido>, ErrorHttp> {
    let actualizado = {
        let mut almacen = estado
            .almacen
            .lock()
            .map_err(|_| error_interno("error interno al acceder a la base de datos"))?;
        almacen
            .actualizar_tipo_movimiento(id, cuerpo.tipo)
            .map_err(|_| error_interno("no se pudo actualizar el tipo del movimiento"))?
    };

    let Some(mov) = actualizado else {
        return Err((
            StatusCode::NOT_FOUND,
            Json(ErrorApi {
                error: "movimiento no encontrado".to_string(),
            }),
        ));
    };

    eprintln!("PATCH /movimientos/{id}/tipo tipo={}", cuerpo.tipo.codigo());
    Ok(Json(mov))
}

async fn listar_reglas(
    State(estado): State<Estado>,
) -> Result<Json<Vec<ReglaPersistida>>, ErrorHttp> {
    let reglas = {
        let almacen = estado
            .almacen
            .lock()
            .map_err(|_| error_interno("error interno al acceder a la base de datos"))?;
        almacen
            .listar_reglas()
            .map_err(|_| error_interno("no se pudieron consultar las reglas"))?
    };

    eprintln!("GET /reglas total={}", reglas.len());
    Ok(Json(reglas))
}

async fn crear_regla(
    State(estado): State<Estado>,
    Json(cuerpo): Json<CuerpoNuevaRegla>,
) -> Result<Json<RespuestaRegla>, ErrorHttp> {
    if cuerpo.patron.trim().is_empty() || cuerpo.categoria.trim().is_empty() {
        return Err(error_peticion("el patrón y la categoría son obligatorios"));
    }

    let (regla, movimientos_actualizados) = {
        let mut almacen = estado
            .almacen
            .lock()
            .map_err(|_| error_interno("error interno al acceder a la base de datos"))?;
        almacen
            .guardar_regla(&cuerpo.patron, &cuerpo.categoria, cuerpo.prioridad)
            .map_err(|_| error_interno("no se pudo guardar la regla"))?
    };

    eprintln!(
        "POST /reglas id={} actualizados={}",
        regla.id, movimientos_actualizados
    );

    Ok(Json(RespuestaRegla {
        regla,
        movimientos_actualizados,
    }))
}

async fn imputar_mes(
    State(estado): State<Estado>,
    Path(id): Path<i64>,
    Json(cuerpo): Json<CuerpoImputarMes>,
) -> Result<Json<MovimientoPersistido>, ErrorHttp> {
    let mes = match cuerpo.mes.as_deref() {
        None => None,
        Some(texto) => Some(
            parsear_mes(texto)
                .ok_or_else(|| error_peticion("el mes debe tener el formato AAAA-MM"))?,
        ),
    };

    let actualizado = {
        let mut almacen = estado
            .almacen
            .lock()
            .map_err(|_| error_interno("error interno al acceder a la base de datos"))?;
        almacen
            .imputar_mes(id, mes)
            .map_err(|_| error_interno("no se pudo cambiar el mes del movimiento"))?
    };

    let Some(mov) = actualizado else {
        return Err((
            StatusCode::NOT_FOUND,
            Json(ErrorApi {
                error: "movimiento no encontrado".to_string(),
            }),
        ));
    };

    eprintln!("PATCH /movimientos/{id}/mes mes={:?}", cuerpo.mes);
    Ok(Json(mov))
}

async fn listar_patrones_tipo(
    State(estado): State<Estado>,
) -> Result<Json<Vec<PatronTipoPersistido>>, ErrorHttp> {
    let almacen = estado
        .almacen
        .lock()
        .map_err(|_| error_interno("error interno al acceder a la base de datos"))?;
    let patrones = almacen
        .listar_patrones_tipo()
        .map_err(|_| error_interno("no se pudieron consultar los patrones de tipo"))?;
    eprintln!("GET /patrones-tipo total={}", patrones.len());
    Ok(Json(patrones))
}

async fn guardar_patron_tipo(
    State(estado): State<Estado>,
    Json(cuerpo): Json<CuerpoPatronTipo>,
) -> Result<Json<PatronTipoPersistido>, ErrorHttp> {
    if cuerpo.patron.trim().is_empty() {
        return Err(error_peticion("el patrón no puede estar vacío"));
    }
    let mut almacen = estado
        .almacen
        .lock()
        .map_err(|_| error_interno("error interno al acceder a la base de datos"))?;
    let guardado = almacen
        .guardar_patron_tipo(&cuerpo.patron, cuerpo.tipo)
        .map_err(|_| error_interno("no se pudo guardar el patrón de tipo"))?;
    eprintln!("POST /patrones-tipo id={}", guardado.id);
    Ok(Json(guardado))
}

async fn borrar_patron_tipo(
    State(estado): State<Estado>,
    Path(id): Path<i64>,
) -> Result<StatusCode, ErrorHttp> {
    let mut almacen = estado
        .almacen
        .lock()
        .map_err(|_| error_interno("error interno al acceder a la base de datos"))?;
    let existia = almacen
        .borrar_patron_tipo(id)
        .map_err(|_| error_interno("no se pudo borrar el patrón de tipo"))?;
    eprintln!("DELETE /patrones-tipo/{id} existia={existia}");
    if existia {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err((
            StatusCode::NOT_FOUND,
            Json(ErrorApi {
                error: "patrón no encontrado".to_string(),
            }),
        ))
    }
}

async fn reclasificar(
    State(estado): State<Estado>,
) -> Result<Json<ResumenReclasificacion>, ErrorHttp> {
    let mut almacen = estado
        .almacen
        .lock()
        .map_err(|_| error_interno("error interno al acceder a la base de datos"))?;
    let resumen = almacen
        .reclasificar_todo()
        .map_err(|_| error_interno("no se pudo reclasificar"))?;
    eprintln!(
        "POST /reclasificar tipos={} cat_regla={} cat_recurrentes={}",
        resumen.tipos, resumen.categorias_regla, resumen.categorias_recurrentes
    );
    Ok(Json(resumen))
}

async fn corregir_categoria(
    State(estado): State<Estado>,
    Path(id): Path<i64>,
    Json(cuerpo): Json<CuerpoCorregirCategoria>,
) -> Result<Json<MovimientoPersistido>, ErrorHttp> {
    if cuerpo.categoria.trim().is_empty() {
        return Err(error_peticion("la categoría no puede estar vacía"));
    }

    let actualizado = {
        let mut almacen = estado
            .almacen
            .lock()
            .map_err(|_| error_interno("error interno al acceder a la base de datos"))?;
        almacen
            .corregir_categoria_movimiento(id, &cuerpo.categoria, cuerpo.recordar)
            .map_err(|_| error_interno("no se pudo actualizar la categoría"))?
    };

    let Some(mov) = actualizado else {
        return Err((
            StatusCode::NOT_FOUND,
            Json(ErrorApi {
                error: "movimiento no encontrado".to_string(),
            }),
        ));
    };

    eprintln!(
        "PATCH /movimientos/{id}/categoria recordar={}",
        cuerpo.recordar
    );
    Ok(Json(mov))
}

async fn obtener_recurrentes(
    State(estado): State<Estado>,
) -> Result<Json<AnalisisRecurrentes>, ErrorHttp> {
    let persistidos = {
        let almacen = estado
            .almacen
            .lock()
            .map_err(|_| error_interno("error interno al acceder a la base de datos"))?;
        almacen
            .listar_movimientos(&FiltroMovimientos::default())
            .map_err(|_| error_interno("no se pudieron consultar los movimientos"))?
    };

    let movimientos: Vec<_> = persistidos.into_iter().map(|m| m.movimiento).collect();
    let analisis = analizar_recurrentes(&movimientos);
    eprintln!("GET /recurrentes detectados={}", analisis.recurrentes.len());
    Ok(Json(analisis))
}

async fn listar_metas(
    State(estado): State<Estado>,
    Query(query): Query<QueryMetas>,
) -> Result<Json<Vec<MetaConProyeccion>>, ErrorHttp> {
    let hoy = query.fecha.unwrap_or_else(fecha_hoy_utc);
    let (metas, persistidos) = {
        let almacen = estado
            .almacen
            .lock()
            .map_err(|_| error_interno("error interno al acceder a la base de datos"))?;
        let metas = almacen
            .listar_metas()
            .map_err(|_| error_interno("no se pudieron consultar las metas"))?;
        let movs = almacen
            .listar_movimientos(&FiltroMovimientos::default())
            .map_err(|_| error_interno("no se pudieron consultar los movimientos"))?;
        (metas, movs)
    };

    let movimientos: Vec<_> = persistidos.into_iter().map(|m| m.movimiento).collect();
    let respuesta: Vec<MetaConProyeccion> = metas
        .into_iter()
        .map(|meta| {
            let ahorro = ahorro_mensual_medio(&movimientos, &meta.meta.divisa);
            let proyeccion = proyectar_meta(&meta.meta, ahorro, hoy);
            MetaConProyeccion { meta, proyeccion }
        })
        .collect();

    eprintln!("GET /metas total={}", respuesta.len());
    Ok(Json(respuesta))
}

async fn guardar_meta(
    State(estado): State<Estado>,
    Query(query): Query<QueryMetas>,
    Json(cuerpo): Json<CuerpoMeta>,
) -> Result<Json<MetaConProyeccion>, ErrorHttp> {
    if cuerpo.nombre.trim().is_empty() || cuerpo.divisa.trim().is_empty() {
        return Err(error_peticion("el nombre y la divisa son obligatorios"));
    }
    if cuerpo.objetivo.centimos() <= 0 {
        return Err(error_peticion(
            "el importe objetivo debe ser mayor que cero",
        ));
    }
    if cuerpo.ahorrado.centimos() < 0 {
        return Err(error_peticion("el importe ahorrado no puede ser negativo"));
    }

    let hoy = query.fecha.unwrap_or_else(fecha_hoy_utc);
    let nueva = Meta {
        nombre: cuerpo.nombre,
        objetivo: cuerpo.objetivo,
        ahorrado: cuerpo.ahorrado,
        divisa: cuerpo.divisa,
        fecha_objetivo: cuerpo.fecha_objetivo,
    };

    let (meta, persistidos) = {
        let mut almacen = estado
            .almacen
            .lock()
            .map_err(|_| error_interno("error interno al acceder a la base de datos"))?;
        let meta = almacen
            .guardar_meta(&nueva)
            .map_err(|_| error_interno("no se pudo guardar la meta"))?;
        let movs = almacen
            .listar_movimientos(&FiltroMovimientos::default())
            .map_err(|_| error_interno("no se pudieron consultar los movimientos"))?;
        (meta, movs)
    };

    let movimientos: Vec<_> = persistidos.into_iter().map(|m| m.movimiento).collect();
    let ahorro = ahorro_mensual_medio(&movimientos, &meta.meta.divisa);
    let proyeccion = proyectar_meta(&meta.meta, ahorro, hoy);

    eprintln!("POST /metas id={}", meta.id);
    Ok(Json(MetaConProyeccion { meta, proyeccion }))
}

async fn obtener_sugerencias(
    State(estado): State<Estado>,
    Query(query): Query<QueryMetas>,
) -> Result<Json<Vec<Sugerencia>>, ErrorHttp> {
    let hoy = query.fecha.unwrap_or_else(fecha_hoy_utc);
    let (persistidos, metas_pers) = {
        let almacen = estado
            .almacen
            .lock()
            .map_err(|_| error_interno("error interno al acceder a la base de datos"))?;
        let movs = almacen
            .listar_movimientos(&FiltroMovimientos::default())
            .map_err(|_| error_interno("no se pudieron consultar los movimientos"))?;
        let metas = almacen
            .listar_metas()
            .map_err(|_| error_interno("no se pudieron consultar las metas"))?;
        (movs, metas)
    };

    let movimientos: Vec<_> = persistidos.into_iter().map(|m| m.movimiento).collect();
    let metas: Vec<_> = metas_pers.into_iter().map(|m| m.meta).collect();
    let sugerencias = generar_sugerencias(&movimientos, &metas, hoy);

    eprintln!("GET /sugerencias total={}", sugerencias.len());
    Ok(Json(sugerencias))
}

async fn estado_asistente(State(estado): State<Estado>) -> Json<EstadoLlm> {
    let info = estado
        .llm
        .as_ref()
        .map(ConfigLlm::estado)
        .unwrap_or_else(estado_desactivado);
    Json(info)
}

async fn chat_asistente(
    State(estado): State<Estado>,
    Json(cuerpo): Json<CuerpoChat>,
) -> Result<Json<RespuestaChat>, ErrorHttp> {
    let mensaje = cuerpo.mensaje.trim();
    if mensaje.is_empty() {
        return Err(error_peticion("el mensaje no puede estar vacío"));
    }

    let Some(config_llm) = estado.llm.clone() else {
        return Err((
            StatusCode::SERVICE_UNAVAILABLE,
            Json(ErrorApi {
                error: "Asistente IA desactivado. Configura FINANZAS_LLM_URL, FINANZAS_LLM_MODEL y (si aplica) FINANZAS_LLM_API_KEY antes de arrancar el servidor.".to_string(),
            }),
        ));
    };

    let hoy = fecha_hoy_utc();
    let (contexto, herramientas) = {
        let almacen = estado
            .almacen
            .lock()
            .map_err(|_| error_interno("error interno al acceder a la base de datos"))?;
        let persistidos = almacen
            .listar_movimientos(&FiltroMovimientos::default())
            .map_err(|_| error_interno("no se pudieron consultar los movimientos"))?;
        let metas_pers = almacen
            .listar_metas()
            .map_err(|_| error_interno("no se pudieron consultar las metas"))?;

        let movimientos: Vec<_> = persistidos.into_iter().map(|m| m.movimiento).collect();
        let metas: Vec<_> = metas_pers.into_iter().map(|m| m.meta).collect();
        let resumen = calcular_resumen(&movimientos);
        let capacidad = calcular_capacidad_mensual(&movimientos, &metas, hoy);
        let recurrentes = analizar_recurrentes(&movimientos);
        let metas_proy: Vec<_> = metas
            .iter()
            .map(|m| {
                let ahorro = ahorro_mensual_medio(&movimientos, &m.divisa);
                (m.clone(), proyectar_meta(m, ahorro, hoy))
            })
            .collect();
        let sugerencias = generar_sugerencias(&movimientos, &metas, hoy);

        let herramientas = vec![
            format!(
                "calcular_resumen ({} operativos de {} movimientos)",
                resumen.movimientos_operativos, resumen.total_movimientos
            ),
            format!("calcular_capacidad_mensual ({} divisas)", capacidad.len()),
            format!(
                "analizar_recurrentes ({} detectados)",
                recurrentes.recurrentes.len()
            ),
            format!(
                "proyectar_metas ({} metas) · generar_sugerencias ({})",
                metas_proy.len(),
                sugerencias.len()
            ),
        ];

        let contexto = construir_contexto_financiero(
            &resumen,
            &capacidad,
            &recurrentes,
            &metas_proy,
            &sugerencias,
        );
        (contexto, herramientas)
    };

    let respuesta = conversar(&config_llm, &contexto, &cuerpo.historial, mensaje)
        .await
        .map_err(|err| (StatusCode::BAD_GATEWAY, Json(ErrorApi { error: err })))?;

    eprintln!("POST /asistente/chat ok");
    Ok(Json(RespuestaChat {
        respuesta,
        herramientas,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn flujo_completo_importar_categorizar_corregir_y_recordar() {
        let estado: Estado = Arc::new(EstadoApp {
            almacen: Mutex::new(Almacen::en_memoria().expect("BD en memoria")),
            llm: None,
        });

        let rev_csv = Bytes::from_static(include_bytes!("../../../fixtures/revolut_ejemplo.csv"));
        let bbva_csv = Bytes::from_static(include_bytes!("../../../fixtures/bbva_ejemplo.csv"));
        let tr_csv = Bytes::from_static(include_bytes!(
            "../../../fixtures/trade_republic_ejemplo.csv"
        ));

        // 1ª importación Revolut (categorizada automáticamente con reglas por defecto)
        let Json(r1) = importar(
            State(Arc::clone(&estado)),
            Query(QueryImportar::solo_banco(Banco::Revolut)),
            rev_csv.clone(),
        )
        .await
        .expect("importar revolut");
        assert_eq!(r1.importados, 6);
        assert_eq!(r1.duplicados, 0);
        assert_eq!(r1.omitidos, 2);
        assert!(r1.errores.is_empty());

        // 2ª importación Revolut: todo duplicado
        let Json(r2) = importar(
            State(Arc::clone(&estado)),
            Query(QueryImportar::solo_banco(Banco::Revolut)),
            rev_csv,
        )
        .await
        .expect("reimportar revolut");
        assert_eq!(r2.importados, 0);
        assert_eq!(r2.duplicados, 6);

        // BBVA y Trade Republic
        let Json(rb) = importar(
            State(Arc::clone(&estado)),
            Query(QueryImportar::solo_banco(Banco::Bbva)),
            bbva_csv,
        )
        .await
        .expect("importar bbva");
        assert_eq!(rb.importados, 5);

        let Json(rt) = importar(
            State(Arc::clone(&estado)),
            Query(QueryImportar::solo_banco(Banco::TradeRepublic)),
            tr_csv,
        )
        .await
        .expect("importar trade republic");
        assert_eq!(rt.importados, 5);

        // Verificar que Cafeteria Sol se categorizó como Restauración
        let Json(restauracion) = listar_movimientos(
            State(Arc::clone(&estado)),
            Query(QueryMovimientos {
                banco: Some(Banco::Revolut),
                desde: None,
                hasta: None,
                categoria: Some("Restauración".to_string()),
                tipo: None,
            }),
        )
        .await
        .expect("listar restauración");
        assert_eq!(restauracion.len(), 2);

        // Corregir manualmente Cafeteria Sol -> "Trabajo" con recordar=true
        let id_cafe = restauracion[0].id;
        let Json(corregido) = corregir_categoria(
            State(Arc::clone(&estado)),
            Path(id_cafe),
            Json(CuerpoCorregirCategoria {
                categoria: "Trabajo".to_string(),
                recordar: true,
            }),
        )
        .await
        .expect("corregir categoría");
        assert_eq!(corregido.movimiento.categoria.as_deref(), Some("Trabajo"));

        // Una nueva importación con el mismo concepto debe heredar "Trabajo" automáticamente
        let nuevo_cafe = Bytes::from_static(
            b"Type,Product,Started Date,Completed Date,Description,Amount,Fee,Currency,State,Balance\nCARD_PAYMENT,Current,2026-02-10 09:00:00,2026-02-10 09:01:00,Cafeteria Sol,-2.80,0.00,EUR,COMPLETED,2000.00\n",
        );
        let Json(r_nuevo) = importar(
            State(Arc::clone(&estado)),
            Query(QueryImportar::solo_banco(Banco::Revolut)),
            nuevo_cafe,
        )
        .await
        .expect("importar nuevo café");
        assert_eq!(r_nuevo.importados, 1);

        let Json(trabajo) = listar_movimientos(
            State(Arc::clone(&estado)),
            Query(QueryMovimientos {
                banco: Some(Banco::Revolut),
                desde: None,
                hasta: None,
                categoria: Some("Trabajo".to_string()),
                tipo: None,
            }),
        )
        .await
        .expect("listar trabajo");
        assert_eq!(trabajo.len(), 2); // el corregido + el nuevo importado

        // GET /resumen global incluye por_categoria y capacidad_mensual
        let Json(resp_resumen) = obtener_resumen(
            State(Arc::clone(&estado)),
            Query(QueryResumen {
                desde: None,
                hasta: None,
                fecha: None,
            }),
        )
        .await
        .expect("obtener resumen");
        assert_eq!(resp_resumen.resumen.total_movimientos, 17);
        assert!(
            resp_resumen
                .resumen
                .por_categoria
                .iter()
                .any(|c| c.categoria == "Trabajo")
        );
        assert!(!resp_resumen.capacidad_mensual.is_empty());

        // Reclasificar un movimiento a Extraordinario y comprobar exclusión
        let Json(act_tipo) = actualizar_tipo(
            State(Arc::clone(&estado)),
            Path(id_cafe),
            Json(CuerpoActualizarTipo {
                tipo: TipoMovimiento::Extraordinario,
            }),
        )
        .await
        .expect("actualizar tipo");
        assert_eq!(act_tipo.movimiento.tipo, TipoMovimiento::Extraordinario);

        // Crear meta "Coche" y verificar proyección al ritmo actual
        let hoy = NaiveDate::from_ymd_opt(2026, 3, 1).expect("fecha");
        let Json(meta_res) = guardar_meta(
            State(Arc::clone(&estado)),
            Query(QueryMetas { fecha: Some(hoy) }),
            Json(CuerpoMeta {
                nombre: "Coche".to_string(),
                objetivo: Dinero::desde_centimos(1_200_000),
                ahorrado: Dinero::desde_centimos(200_000),
                divisa: "EUR".to_string(),
                fecha_objetivo: NaiveDate::from_ymd_opt(2027, 11, 1).expect("fecha objetivo"),
            }),
        )
        .await
        .expect("guardar meta");
        assert_eq!(meta_res.meta.meta.nombre, "Coche");
        assert_eq!(
            meta_res.proyeccion.restante,
            Dinero::desde_centimos(1_000_000)
        );
        assert!(
            meta_res
                .proyeccion
                .meses_estimados_al_ritmo_actual
                .is_some()
        );

        let Json(metas) = listar_metas(
            State(Arc::clone(&estado)),
            Query(QueryMetas { fecha: Some(hoy) }),
        )
        .await
        .expect("listar metas");
        assert_eq!(metas.len(), 1);

        let Json(rec) = obtener_recurrentes(State(Arc::clone(&estado)))
            .await
            .expect("obtener recurrentes");
        assert!(!rec.por_divisa.is_empty());

        let Json(sugs) = obtener_sugerencias(
            State(Arc::clone(&estado)),
            Query(QueryMetas { fecha: Some(hoy) }),
        )
        .await
        .expect("obtener sugerencias");
        assert!(!sugs.is_empty());

        let Json(est_ia) = estado_asistente(State(Arc::clone(&estado))).await;
        assert!(!est_ia.activo);

        let err_chat = chat_asistente(
            State(estado),
            Json(CuerpoChat {
                mensaje: "¿Cómo voy este mes?".to_string(),
                historial: Vec::new(),
            }),
        )
        .await
        .expect_err("debe devolver 503 si IA está desactivada");
        assert_eq!(err_chat.0, StatusCode::SERVICE_UNAVAILABLE);
    }

    #[test]
    fn parsear_mes_acepta_solo_aaaa_mm_valido() {
        assert_eq!(parsear_mes("2026-11"), Some((2026, 11)));
        assert_eq!(parsear_mes("2026-01"), Some((2026, 1)));
        for malo in [
            "2026-13",
            "2026-00",
            "2026-1",
            "26-11",
            "2026/11",
            "",
            "abc",
            "2026-11-01",
        ] {
            assert_eq!(parsear_mes(malo), None, "{malo}");
        }
    }

    #[tokio::test]
    async fn imputar_mes_valida_formato_y_existencia() {
        let estado: Estado = Arc::new(EstadoApp {
            almacen: Mutex::new(Almacen::en_memoria().expect("BD en memoria")),
            llm: None,
        });

        let invalido = imputar_mes(
            State(Arc::clone(&estado)),
            Path(1),
            Json(CuerpoImputarMes {
                mes: Some("2026-13".to_string()),
            }),
        )
        .await
        .expect_err("mes inválido");
        assert_eq!(invalido.0, StatusCode::BAD_REQUEST);

        let inexistente = imputar_mes(
            State(estado),
            Path(42),
            Json(CuerpoImputarMes {
                mes: Some("2026-11".to_string()),
            }),
        )
        .await
        .expect_err("id inexistente");
        assert_eq!(inexistente.0, StatusCode::NOT_FOUND);
    }
}
