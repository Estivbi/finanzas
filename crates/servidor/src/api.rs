//! Endpoints JSON mínimos sobre Axum.
//!
//! Capa fina sin lógica de negocio: delega el parseo y los resúmenes en `nucleo`
//! y la persistencia en `almacen`. Los logs solo registran rutas y recuentos,
//! nunca importes, conceptos ni datos bancarios.

use std::sync::{Arc, Mutex};

use axum::body::Bytes;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::NaiveDate;
use nucleo::importadores::Importador;
use nucleo::importadores::bbva::ImportadorBbva;
use nucleo::importadores::revolut::ImportadorRevolut;
use nucleo::importadores::trade_republic::ImportadorTradeRepublic;
use nucleo::modelo::{Banco, ErrorFila, Movimiento};
use nucleo::resumen::{Resumen, calcular_resumen};
use serde::{Deserialize, Serialize};

use crate::almacen::{Almacen, FiltroMovimientos};

type Estado = Arc<Mutex<Almacen>>;
type ErrorHttp = (StatusCode, Json<ErrorApi>);

#[derive(Debug, Serialize)]
struct ErrorApi {
    error: &'static str,
}

#[derive(Deserialize)]
struct QueryImportar {
    banco: Banco,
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
}

#[derive(Deserialize)]
struct QueryResumen {
    desde: Option<NaiveDate>,
    hasta: Option<NaiveDate>,
}

fn error_interno(mensaje: &'static str) -> ErrorHttp {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(ErrorApi { error: mensaje }),
    )
}

/// Construye el router HTTP con los endpoints del Hito 3 (sin CORS).
pub fn router(almacen: Almacen) -> Router {
    let estado: Estado = Arc::new(Mutex::new(almacen));

    Router::new()
        .route("/importar", post(importar))
        .route("/movimientos", get(listar_movimientos))
        .route("/resumen", get(obtener_resumen))
        .with_state(estado)
}

async fn importar(
    State(estado): State<Estado>,
    Query(query): Query<QueryImportar>,
    cuerpo: Bytes,
) -> Result<Json<RespuestaImportar>, ErrorHttp> {
    let resultado = match query.banco {
        Banco::Revolut => ImportadorRevolut.importar(cuerpo.as_ref()),
        Banco::Bbva => ImportadorBbva.importar(cuerpo.as_ref()),
        Banco::TradeRepublic => ImportadorTradeRepublic.importar(cuerpo.as_ref()),
    };

    let (importados, duplicados) = {
        let mut almacen = estado
            .lock()
            .map_err(|_| error_interno("error interno al acceder a la base de datos"))?;
        almacen
            .insertar_movimientos(&resultado.movimientos)
            .map_err(|_| error_interno("no se pudieron guardar los movimientos"))?
    };

    eprintln!(
        "POST /importar banco={} importados={} duplicados={} omitidos={} errores={}",
        query.banco,
        importados,
        duplicados,
        resultado.omitidos,
        resultado.errores.len()
    );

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
) -> Result<Json<Vec<Movimiento>>, ErrorHttp> {
    let filtro = FiltroMovimientos {
        banco: query.banco,
        desde: query.desde,
        hasta: query.hasta,
    };

    let movimientos = {
        let almacen = estado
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
) -> Result<Json<Resumen>, ErrorHttp> {
    let filtro = FiltroMovimientos {
        banco: None,
        desde: query.desde,
        hasta: query.hasta,
    };

    let movimientos = {
        let almacen = estado
            .lock()
            .map_err(|_| error_interno("error interno al acceder a la base de datos"))?;
        almacen
            .listar_movimientos(&filtro)
            .map_err(|_| error_interno("no se pudo calcular el resumen"))?
    };

    let resumen = calcular_resumen(&movimientos);
    eprintln!("GET /resumen movimientos={}", resumen.total_movimientos);
    Ok(Json(resumen))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn flujo_completo_importar_deduplicar_listar_y_resumen() {
        let estado: Estado = Arc::new(Mutex::new(Almacen::en_memoria().expect("BD en memoria")));

        let rev_csv = Bytes::from_static(include_bytes!("../../../fixtures/revolut_ejemplo.csv"));
        let bbva_csv = Bytes::from_static(include_bytes!("../../../fixtures/bbva_ejemplo.csv"));
        let tr_csv = Bytes::from_static(include_bytes!(
            "../../../fixtures/trade_republic_ejemplo.csv"
        ));

        // 1ª importación Revolut
        let Json(r1) = importar(
            State(Arc::clone(&estado)),
            Query(QueryImportar {
                banco: Banco::Revolut,
            }),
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
            Query(QueryImportar {
                banco: Banco::Revolut,
            }),
            rev_csv,
        )
        .await
        .expect("reimportar revolut");
        assert_eq!(r2.importados, 0);
        assert_eq!(r2.duplicados, 6);

        // BBVA y Trade Republic
        let Json(rb) = importar(
            State(Arc::clone(&estado)),
            Query(QueryImportar { banco: Banco::Bbva }),
            bbva_csv,
        )
        .await
        .expect("importar bbva");
        assert_eq!(rb.importados, 5);

        let Json(rt) = importar(
            State(Arc::clone(&estado)),
            Query(QueryImportar {
                banco: Banco::TradeRepublic,
            }),
            tr_csv,
        )
        .await
        .expect("importar trade republic");
        assert_eq!(rt.importados, 5);

        // GET /movimientos filtrado por banco
        let Json(movs_tr) = listar_movimientos(
            State(Arc::clone(&estado)),
            Query(QueryMovimientos {
                banco: Some(Banco::TradeRepublic),
                desde: None,
                hasta: None,
            }),
        )
        .await
        .expect("listar trade republic");
        assert_eq!(movs_tr.len(), 5);

        // GET /resumen global
        let Json(resumen) = obtener_resumen(
            State(Arc::clone(&estado)),
            Query(QueryResumen {
                desde: None,
                hasta: None,
            }),
        )
        .await
        .expect("obtener resumen");
        assert_eq!(resumen.total_movimientos, 16);
        assert_eq!(resumen.por_divisa.len(), 2); // EUR y USD
        assert_eq!(resumen.por_banco.len(), 4); // Revolut EUR, Revolut USD, BBVA EUR, TR EUR
    }
}
