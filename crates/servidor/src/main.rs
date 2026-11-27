//! Capa fina de entrada local para `finanzas`.
//!
//! En los hitos 1 y 2 actúa como utilidad mínima de consola para probar los
//! importadores bancarios sin añadir dependencias de CLI (`clap`). En el Hito 3
//! evolucionará al servidor HTTP enlazado solo a `127.0.0.1`.

use std::collections::HashSet;
use std::env;
use std::fs::File;
use std::process::ExitCode;

use nucleo::importadores::bbva::ImportadorBbva;
use nucleo::importadores::revolut::ImportadorRevolut;
use nucleo::importadores::trade_republic::ImportadorTradeRepublic;
use nucleo::importadores::{Importador, deduplicar};
use nucleo::modelo::Banco;

fn parsear_banco(arg: &str) -> Option<(Banco, &'static str)> {
    match arg {
        "revolut" => Some((Banco::Revolut, "fixtures/revolut_ejemplo.csv")),
        "bbva" => Some((Banco::Bbva, "fixtures/bbva_ejemplo.csv")),
        "trade_republic" => Some((Banco::TradeRepublic, "fixtures/trade_republic_ejemplo.csv")),
        _ => None,
    }
}

fn main() -> ExitCode {
    let mut args = env::args().skip(1);
    let banco_arg = args.next().unwrap_or_else(|| "revolut".to_string());

    let Some((banco, fixture_defecto)) = parsear_banco(&banco_arg) else {
        eprintln!(
            "Banco desconocido '{banco_arg}'. Uso: servidor [revolut|bbva|trade_republic] [ruta_csv]"
        );
        return ExitCode::FAILURE;
    };

    let ruta = args.next().unwrap_or_else(|| fixture_defecto.to_string());
    let archivo = match File::open(&ruta) {
        Ok(f) => f,
        Err(err) => {
            eprintln!("No se pudo abrir '{ruta}': {err}");
            return ExitCode::FAILURE;
        }
    };

    let resultado = match banco {
        Banco::Revolut => ImportadorRevolut.importar(archivo),
        Banco::Bbva => ImportadorBbva.importar(archivo),
        Banco::TradeRepublic => ImportadorTradeRepublic.importar(archivo),
    };

    let existentes = HashSet::new();
    let (movimientos, duplicados) = deduplicar(&existentes, resultado.movimientos);

    println!("finanzas v{} — importación {}", nucleo::VERSION, banco);
    println!(
        "{:<10}  {:>10}  {:>8}  {:<4}  {:<10}  Concepto",
        "Fecha", "Importe", "Comisión", "Div", "Cuenta"
    );
    for mov in &movimientos {
        println!(
            "{:<10}  {:>10}  {:>8}  {:<4}  {:<10}  {}",
            mov.fecha,
            mov.importe.to_string(),
            mov.comision.to_string(),
            mov.divisa,
            mov.cuenta,
            mov.concepto
        );
    }

    println!(
        "\nResumen: {} importados, {} duplicados, {} omitidos, {} errores.",
        movimientos.len(),
        duplicados,
        resultado.omitidos,
        resultado.errores.len()
    );

    for err in &resultado.errores {
        eprintln!("Error: {err}");
    }

    ExitCode::SUCCESS
}
