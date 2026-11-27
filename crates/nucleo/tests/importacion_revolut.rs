//! Tests de integración del importador Revolut sobre `fixtures/revolut_ejemplo.csv`.

use std::collections::HashSet;
use std::fs::File;
use std::path::Path;

use nucleo::importadores::revolut::ImportadorRevolut;
use nucleo::importadores::{Importador, deduplicar};
use nucleo::modelo::{Banco, Dinero};

fn ruta_fixture_revolut() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("crates/nucleo debe vivir dos niveles por debajo de la raíz del workspace")
        .join("fixtures/revolut_ejemplo.csv")
}

#[test]
fn importa_fixture_revolut_completo_y_deduplica_reimportacion() {
    let archivo = File::open(ruta_fixture_revolut()).expect("no se pudo abrir fixture Revolut");
    let res = ImportadorRevolut.importar(archivo);

    assert!(
        res.errores.is_empty(),
        "errores inesperados: {:?}",
        res.errores
    );
    assert_eq!(res.omitidos, 2); // PENDING + REVERTED
    assert_eq!(res.movimientos.len(), 6);

    // Nómina ficticia
    assert_eq!(res.movimientos[0].banco, Banco::Revolut);
    assert_eq!(res.movimientos[0].importe, Dinero::desde_centimos(240_000));
    assert_eq!(res.movimientos[0].divisa, "EUR");

    // Dos cafés idénticos el mismo día: ambos importados con huellas distintas
    assert_eq!(res.movimientos[1].concepto, "Cafeteria Sol");
    assert_eq!(res.movimientos[2].concepto, "Cafeteria Sol");
    assert_ne!(res.movimientos[1].huella, res.movimientos[2].huella);

    // Concepto con coma entrecomillada
    assert_eq!(res.movimientos[3].concepto, "Libreria Central, SL");
    assert_eq!(res.movimientos[3].importe, Dinero::desde_centimos(-1_890));

    // Movimiento con comisión separada
    assert_eq!(res.movimientos[4].importe, Dinero::desde_centimos(-10_000));
    assert_eq!(res.movimientos[4].comision, Dinero::desde_centimos(100));

    // Movimiento en USD
    assert_eq!(res.movimientos[5].divisa, "USD");
    assert_eq!(res.movimientos[5].importe, Dinero::desde_centimos(-1_550));

    // Reimportación idempotente: todo debe deduplicarse
    let existentes: HashSet<String> = res.movimientos.iter().map(|m| m.huella.clone()).collect();
    let archivo_segunda_vez =
        File::open(ruta_fixture_revolut()).expect("no se pudo reabrir fixture Revolut");
    let segunda = ImportadorRevolut.importar(archivo_segunda_vez);

    let (unicos, duplicados) = deduplicar(&existentes, segunda.movimientos);
    assert!(unicos.is_empty());
    assert_eq!(duplicados, 6);
}
