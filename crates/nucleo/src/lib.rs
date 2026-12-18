//! Lógica pura de finanzas personales, sin I/O de red ni acceso a disco.
//!
//! Mantener este crate aislado garantiza por compilador que las reglas de negocio
//! (importación, categorización, metas y sugerencias) se puedan probar de forma
//! determinista y rápida sin levantar servidor ni base de datos.

pub mod contexto_ia;
pub mod importadores;
pub mod metas;
pub mod modelo;
pub mod recurrentes;
pub mod reglas;
pub mod resumen;
pub mod sugerencias;
pub mod traspasos;

/// Versión del crate `nucleo`, expuesta para verificar el enlazado del workspace.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
