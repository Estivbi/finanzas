---
trigger: always_on
---

# Cómo explicar el trabajo

Explica las decisiones técnicas y arquitectónicas, no sintaxis ni conceptos básicos del lenguaje.

- **Antes de cada paso:** qué vas a hacer, por qué así y qué alternativa descartaste.
- **En el código:** comenta el porqué de cada módulo y función: qué problema resuelve, qué invariante mantiene, por qué esa estructura de datos. No comentes lo que ya dice la línea.
- **Al terminar cada hito:** resumen corto con las decisiones tomadas, la deuda técnica que queda y el siguiente paso.
- **Decisiones relevantes:** una entrada en `docs/decisiones.md` con contexto, decisión y consecuencias.
- **Dependencias:** al añadir una, di qué aporta, qué alternativa había y qué coste tiene.
