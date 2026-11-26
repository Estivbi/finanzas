# finanzas · reglas del proyecto

Herramienta local de finanzas personales de Carol (BBVA, Trade Republic, Revolut) con metas y sugerencias de ahorro. Uso privado, no se vende, los datos no salen del Mac. La especificación completa está en `docs/spec.md`.

## Stack
- Núcleo y servidor en Rust (workspace de Cargo): crate `nucleo` (lógica pura) y crate `servidor` (axum + SQLite con rusqlite).
- Frontend en `web/`: Vite + React + TypeScript, gestor npm. Se compila y se embebe en el binario.
- Sin servicios de pago ni de nube. No hay despliegue.

## Reglas que no se rompen
1. **Solo datos inventados.** Nunca leas, abras ni pidas CSV, PDF o bases de datos reales. Trabaja con `fixtures/`. Si necesitas ver un formato, pide a Carol una versión anonimizada.
2. **Los datos reales viven fuera del repo**, en `~/Library/Application Support/finanzas/`. No los toques, no los listes y no los copies al workspace.
3. El servidor escucha **solo en `127.0.0.1`**.
4. Sin telemetría, sin analítica, sin llamadas a servicios externos. La IA es opcional y solo local (Ollama en `localhost:11434`).
5. Nada de `*.db`, `data/` ni archivos fuera de `fixtures/` con datos bancarios en git. Hay un test que lo comprueba.
6. Ninguna dependencia nueva sin explicar por qué y esperar el OK de Carol.
7. Dinero siempre como entero en céntimos (`Dinero`), nunca `f64`.
8. Sin `unwrap()` en código que procese datos de entrada.

## Forma de trabajar
- SDD y TDD: primero la especificación y el test, después el código.
- Trabaja en ramas y abre cambios hacia `develop`. A `main` solo con OK de Carol.
- Mensajes de commit y nombres de rama en español.
- Antes de cada hito, usa `/plan`, resume el plan en pocas líneas y espera el OK de Carol.
- No ejecutes comandos destructivos ni fuera de la carpeta del proyecto.

## Cómo explicar
Carol tiene nivel avanzado: no expliques el lenguaje, explica las decisiones. Detalles en `.agents/rules/explicar-decisiones.md`.
