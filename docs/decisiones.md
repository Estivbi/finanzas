# Registro de Decisiones de Arquitectura (ADR)

Este documento registra las decisiones técnicas y de diseño tomadas durante el desarrollo de `finanzas`.
Cada decisión incluye contexto, alternativas descartadas, decisión adoptada y consecuencias.

---

## 0001 - Estructura del proyecto y separación núcleo/servidor
- **Fecha:** 2026-11-26
- **Estado:** Aceptada
- **Contexto:** La herramienta necesita máxima fiabilidad en cálculos financieros, importación tolerante a errores y ejecución local sin dependencias externas ni nube.
- **Decisión:**
  - Workspace Cargo con dos crates: `nucleo` (lógica pura sin I/O de red ni base de datos, testeable unitariamente al 100%) y `servidor` (axum + rusqlite + rust-embed para servir la web embebida).
  - En el Hito 0 se arranca con cero dependencias externas: el test anti-fuga usa `std::fs` directamente y no se crean archivos vacíos de módulos futuros.
  - Modelado de dinero como entero en céntimos (`i64`) encapsulado en tipo `Dinero`.
  - Frontend en React + Vite + TypeScript en carpeta `web/`.
- **Alternativas descartadas:**
  - *Monolito único en un crate:* Mezclaría lógica de negocio y persistencia SQLite/HTTP, dificultando los tests puros de `nucleo`.
  - *Añadir `walkdir` o crates de testing en Hito 0:* Innecesario para recorrer un árbol pequeño; añade dependencias y tiempo de compilación sin beneficio real.
  - *Uso de floats (`f64`) o crates pesados de BigDecimal:* Los céntimos enteros en `i64` son exactos, sin errores de redondeo IEEE-754 y sin sobrecoste de asignación.
- **Consecuencias:** Mayor claridad arquitectónica, compilaciones rápidas (~0.2 s en el esqueleto), cero código muerto y suite de pruebas independiente.
