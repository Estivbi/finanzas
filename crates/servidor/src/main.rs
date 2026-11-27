//! Capa fina de entrada local para `finanzas`.
//!
//! En el Hito 1 actúa como utilidad mínima de consola para importar un CSV de
//! Revolut y listar los movimientos normalizados sin añadir dependencias de CLI.
//! En el Hito 3 evolucionará al servidor HTTP enlazado solo a `127.0.0.1`.

use std::collections::HashSet;
use std::env;
use std::fs::File;
use std::process::ExitCode;

use nucleo::importadores::revolut::ImportadorRevolut;
use nucleo::importadores::{Importador, deduplicar};

const RUTA_POR_DEFECTO: &str = "fixtures/revolut_ejemplo.csv";

fn main() -> ExitCode {
    let ruta = env::args()
        .nth(1)
        .unwrap_or_else(|| RUTA_POR_DEFECTO.to_string());

    let archivo = match File::open(&ruta) {
        Ok(f) => f,
        Err(err) => {
            eprintln!("No se pudo abrir '{ruta}': {err}");
            return ExitCode::FAILURE;
        }
    };

    let resultado = ImportadorRevolut.importar(archivo);
    let existentes = HashSet::new();
    let (movimientos, duplicados) = deduplicar(&existentes, resultado.movimientos);

    println!("finanzas v{} — importación Revolut", nucleo::VERSION);
    println!(
        "{:<10}  {:>10}  {:>8}  {:<4}  {:<10}  Concepto",
        "Fecha", "Importe", "Comisión", "Div", "Cuenta"
    );
    for mov in &movimientos {
        println!(
            "{:<10}  {:>10}  {:>8}  {:<4}  {:<10}  {}",
            mov.fecha, mov.importe, mov.comision, mov.divisa, mov.cuenta, mov.concepto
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
