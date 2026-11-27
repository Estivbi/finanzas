# finanzas · reglas del proyecto

Herramienta local y privada de finanzas personales (BBVA, Trade Republic, Revolut) con metas y sugerencias de ahorro. Los datos no salen del equipo. La especificación completa está en `docs/spec.md`.

## Stack
- Núcleo y servidor en Rust (workspace de Cargo): crate `nucleo` (lógica pura) y crate `servidor` (axum + SQLite con rusqlite).
- Frontend en `web/`: Vite + React + TypeScript, gestor npm. Se compila y se embebe en el binario.
- Sin servicios de pago ni de nube. Sin despliegue remoto.

## Reglas que no se rompen
1. **Solo datos inventados.** Nunca leas, abras ni pidas CSV, PDF o bases de datos reales. Trabaja con `fixtures/`. Si necesitas ver un formato, trabaja solo con una versión anonimizada.
2. **Los datos reales viven fuera del repo**, en `~/Library/Application Support/finanzas/` (configurable con `FINANZAS_DATA_DIR`). No los toques, no los listes y no los copies al workspace.
3. El servidor escucha **solo en `127.0.0.1`** y no abre CORS.
4. Sin telemetría, sin analítica, sin llamadas a servicios externos. La IA es opcional, desactivada por defecto y compatible con servidores locales OpenAI-compatible (Ollama, LM Studio, `llama.cpp`).
5. Nada de `*.db`, `data/` ni archivos fuera de `fixtures/` con datos bancarios en git. Hay un test (`sin_fugas.rs`) que lo comprueba.
6. Ninguna dependencia nueva sin justificar qué aporta, qué alternativa existe y qué coste tiene.
7. Dinero siempre como entero en céntimos (`Dinero`), nunca `f64`.
8. Sin `unwrap()` en código que procese datos de entrada.

## Forma de trabajar
- SDD y TDD: primero la especificación y el test, después el código.
- Trabaja en ramas y abre cambios hacia `develop`. A `main` solo tras revisión y confirmación.
- Mensajes de commit y nombres de rama en español.
- Antes de cada hito, usa `/plan`, resume el plan en pocas líneas y espera confirmación.
- No ejecutes comandos destructivos ni fuera de la carpeta del proyecto.

## Cómo explicar
Documenta decisiones de diseño y arquitectura, no sintaxis básica. Detalles en `.agents/rules/explicar-decisiones.md`.
