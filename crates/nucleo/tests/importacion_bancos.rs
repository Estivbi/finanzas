//! Tests de integración para BBVA, Trade Republic y la unificación de los tres bancos.

use std::collections::HashSet;
use std::fs::File;
use std::path::{Path, PathBuf};

use nucleo::importadores::bbva::ImportadorBbva;
use nucleo::importadores::revolut::ImportadorRevolut;
use nucleo::importadores::trade_republic::ImportadorTradeRepublic;
use nucleo::importadores::{Importador, deduplicar};
use nucleo::modelo::{Banco, Dinero};

fn ruta_fixture(nombre: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("crates/nucleo debe vivir dos niveles por debajo de la raíz del workspace")
        .join("fixtures")
        .join(nombre)
}

#[test]
fn importa_fixture_bbva_completo_y_deduplica_reimportacion() {
    let archivo = File::open(ruta_fixture("bbva_ejemplo.csv")).expect("fixture BBVA");
    let res = ImportadorBbva.importar(archivo);

    assert!(
        res.errores.is_empty(),
        "errores inesperados: {:?}",
        res.errores
    );
    assert_eq!(res.movimientos.len(), 5);

    assert_eq!(res.movimientos[0].banco, Banco::Bbva);
    assert_eq!(res.movimientos[0].importe, Dinero::desde_centimos(240_000));
    assert_eq!(res.movimientos[1].importe, Dinero::desde_centimos(-105_025));

    // Dos cafés iguales el mismo día deben conservarse con huellas distintas
    assert_eq!(res.movimientos[3].concepto, "Cafeteria Estacion");
    assert_eq!(res.movimientos[4].concepto, "Cafeteria Estacion");
    assert_ne!(res.movimientos[3].huella, res.movimientos[4].huella);

    let existentes: HashSet<String> = res.movimientos.iter().map(|m| m.huella.clone()).collect();
    let segunda = ImportadorBbva
        .importar(File::open(ruta_fixture("bbva_ejemplo.csv")).expect("reabrir fixture BBVA"));
    let (unicos, duplicados) = deduplicar(&existentes, segunda.movimientos);
    assert!(unicos.is_empty());
    assert_eq!(duplicados, 5);
}

#[test]
fn importa_fixture_trade_republic_completo_y_deduplica_reimportacion() {
    let archivo =
        File::open(ruta_fixture("trade_republic_ejemplo.csv")).expect("fixture Trade Republic");
    let res = ImportadorTradeRepublic.importar(archivo);

    assert!(
        res.errores.is_empty(),
        "errores inesperados: {:?}",
        res.errores
    );
    assert_eq!(res.movimientos.len(), 5);

    assert_eq!(res.movimientos[0].banco, Banco::TradeRepublic);
    assert_eq!(res.movimientos[0].cuenta, "Efectivo");
    assert_eq!(res.movimientos[0].importe, Dinero::desde_centimos(1_845));
    assert_eq!(res.movimientos[1].importe, Dinero::desde_centimos(-3_210));
    assert_ne!(res.movimientos[3].huella, res.movimientos[4].huella);

    let existentes: HashSet<String> = res.movimientos.iter().map(|m| m.huella.clone()).collect();
    let segunda = ImportadorTradeRepublic.importar(
        File::open(ruta_fixture("trade_republic_ejemplo.csv"))
            .expect("reabrir fixture Trade Republic"),
    );
    let (unicos, duplicados) = deduplicar(&existentes, segunda.movimientos);
    assert!(unicos.is_empty());
    assert_eq!(duplicados, 5);
}

#[test]
fn los_tres_bancos_conviven_en_un_mismo_modelo_sin_colisiones() {
    let rev = ImportadorRevolut
        .importar(File::open(ruta_fixture("revolut_ejemplo.csv")).expect("fixture Revolut"));
    let bbva = ImportadorBbva
        .importar(File::open(ruta_fixture("bbva_ejemplo.csv")).expect("fixture BBVA"));
    let tr = ImportadorTradeRepublic.importar(
        File::open(ruta_fixture("trade_republic_ejemplo.csv")).expect("fixture Trade Republic"),
    );

    let mut todos = Vec::new();
    todos.extend(rev.movimientos);
    todos.extend(bbva.movimientos);
    todos.extend(tr.movimientos);

    let total = todos.len();
    let (unicos, duplicados) = deduplicar(&HashSet::new(), todos);
    assert_eq!(total, 16);
    assert_eq!(unicos.len(), 16);
    assert_eq!(duplicados, 0);
}
