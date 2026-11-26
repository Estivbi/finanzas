//! Capa fina HTTP y persistencia local para `finanzas`.
//!
//! Enlazará exclusivamente a `127.0.0.1` y delegará toda la lógica de negocio
//! en `nucleo`. Por ahora solo valida que el binario compila y enlaza el núcleo.

fn main() {
    println!("finanzas v{} — esqueleto listo", nucleo::VERSION);
}
