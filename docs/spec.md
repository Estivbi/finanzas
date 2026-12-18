# Finanzas personales (local y privado) · Especificación

Herramienta local open source (licencia MIT) para llevar ingresos y gastos de BBVA, Trade Republic y Revolut, con metas de ahorro y sugerencias explicables. Los datos no salen del equipo.

Proyecto: `finanzas` (Stibios).

---

## 1. Reglas

Las convenciones de privacidad y arquitectura del proyecto viven en `AGENTS.md` y `docs/decisiones.md`. Este documento es la especificación: qué se construye, cómo y en qué orden.

---

## 2. Qué hace la herramienta

1. **Importa** exportaciones de BBVA, Revolut y Trade Republic y las normaliza a un único modelo de movimiento.
2. **Categoriza** por reglas editables (comercio o concepto → categoría), con posibilidad de corregir a mano y que la corrección se recuerde.
3. **Detecta recurrentes** (suscripciones, recibos, nómina) y los separa de los gastos variables.
4. **Metas**: por ejemplo "coche": importe objetivo, fecha, aportación mensual necesaria y estado (en camino, justo, atrasada).
5. **Sugerencias de ahorro** calculadas por el código, explicables: "este mes gastas X% más que tu media en Y", "estas 3 suscripciones suman Z €/año", "si ahorras N €/mes llegas a la meta en M meses".
6. **Resumen** mensual y anual: ingresos, gastos, tasa de ahorro, por categoría, por banco.
7. (Opcional, fase 3) Un modelo local redacta las sugerencias en lenguaje natural a partir de los números ya calculados. El modelo **no calcula**.

Fuera de alcance: conectar con bancos, multiusuario, nube, app móvil, declaración de impuestos, inversiones en detalle.

---

## 3. Arquitectura

```
finanzas/
├── Cargo.toml                  (workspace)
├── crates/
│   ├── nucleo/                 (lógica pura, sin I/O de red)
│   │   ├── modelo.rs           Movimiento, Categoria, Meta, Dinero
│   │   ├── importadores/       un parser por banco + trait Importador
│   │   ├── reglas.rs           categorización
│   │   ├── recurrentes.rs      detección de recurrentes
│   │   ├── metas.rs            cálculo de metas y proyecciones
│   │   └── sugerencias.rs      reglas de sugerencias explicables
│   └── servidor/               (axum + SQLite)
│       ├── main.rs             arranque, bind a 127.0.0.1, abre el navegador
│       ├── api/                handlers JSON
│       └── almacen.rs          acceso a SQLite
├── web/                        (Vite + React + TypeScript)
├── fixtures/                   datos inventados por banco
├── docs/
│   ├── spec.md                 (este documento)
│   └── decisiones.md
├── AGENTS.md                   (reglas siempre activas)
└── .agents/rules/              (privacidad, explicar decisiones)
```

### Decisiones de diseño (cada una se documenta al implementarla)
- **Dinero como entero en céntimos (`i64`)**, con una newtype `Dinero`. Evita errores de coma flotante. Cada movimiento lleva su divisa.
- **`nucleo` separado de `servidor`.** La lógica de negocio no sabe nada de HTTP ni de SQLite, así que se testea sin levantar nada. El servidor es una capa fina.
- **Un trait `Importador` y un parser por banco**, que devuelve `Result<Vec<Movimiento>, ErrorImportacion>` con fila y motivo. Un archivo malo no rompe la importación entera: se informa qué filas fallaron.
- **Deduplicación** al importar: huella por (cuenta, fecha, importe, concepto normalizado, ocurrencia). Volver a importar el mismo archivo no duplica nada.
- **SQLite con `rusqlite`** y migraciones simples versionadas. Un archivo, fácil de copiar y de hacer copia de seguridad. **La base de datos real vive fuera del repo**, en `~/Library/Application Support/finanzas/` (ruta configurable con `FINANZAS_DATA_DIR`). En desarrollo se usa una base de datos de ejemplo dentro de `fixtures/`.
- **API JSON mínima con `axum`:** `POST /importar`, `GET /movimientos`, `GET /resumen`, `GET/POST /metas`, `GET /sugerencias`, `GET/POST /reglas`.
- **Frontend React** compilado y **embebido en el binario** con `rust-embed`, para que `cargo run` sirva todo. En desarrollo, Vite con proxy a la API.
- **Sugerencias basadas en reglas, no en IA.** Cada sugerencia lleva los números que la justifican. La IA, si se usa, solo reescribe.

### Dependencias previstas (justificar cada una al añadirla)
`axum`, `tokio`, `rusqlite`, `serde` / `serde_json`, `csv`, `chrono`, `rust-embed`, `thiserror`, `tracing`. Frontend: React, Vite, y una librería de gráficas ligera. Nada más sin consultar.

---

## 4. Formatos de entrada

| Banco | Formato soportado | Cosas a vigilar |
|---|---|---|
| BBVA | Excel (`.xlsx`) y CSV | Cabeceras con texto previo, fechas dd/mm/aaaa, coma decimal, separador de miles |
| Revolut | CSV (ES / EN) | Varias divisas, estados (`COMPLETED`/`COMPLETADO`, `PENDING`, `DEVUELTO`), comisiones en columna aparte |
| Trade Republic | PDF de extracto y CSV | Bloques multilínea, balance acumulado para signo exacto, `Buy/Sell trade` como inversión |

Para añadir nuevos bancos o ajustar formatos, exporta un archivo real, **anonimízalo** (cambia nombres, IBAN y conceptos personales) y crea una réplica inventada en `fixtures/`, nunca los originales.

---

## 5. Hitos

Cada hito termina con tests en verde, resumen de decisiones y revisión.

| Hito | Contenido | Resultado |
|---|---|---|
| 0 | Repo, workspace, `AGENTS.md` y reglas, `.gitignore`, test anti-fuga de datos, `docs/decisiones.md` | Esqueleto que compila |
| 1 | Modelo (`Dinero`, `Movimiento`) + importador Revolut con fixtures + deduplicación | Importa y lista movimientos por consola |
| 2 | Importadores BBVA y Trade Republic + manejo de errores por fila | Los tres bancos en un mismo modelo |
| 3 | SQLite + API (`importar`, `movimientos`, `resumen`) | API usable con `curl` |
| 4 | Categorización por reglas + corrección manual que se recuerda | Gastos por categoría |
| 5 | Recurrentes + metas (coche) + proyección | "Llegas a la meta en N meses" |
| 6 | Frontend React: importar, movimientos, resumen, metas, reglas; embebido en el binario | `cargo run` abre la app |
| 7 | Sugerencias de ahorro explicables | Panel de sugerencias con su justificación |
| 8 (opcional) | Proveedor LLM local OpenAI-compatible (Ollama, LM Studio, `llama.cpp`) | Texto natural, sin enviar nada fuera |

---

## 5.1 Clasificación automática (hito 9, sin IA)

Objetivo: que al importar, la app detecte sola qué movimientos **no** son ingresos ni gastos reales.

**Traspasos entre cuentas propias (fase 1).** Un traspaso aparece como dos movimientos, uno en cada cuenta. Se emparejan por importe y fecha, sin depender del texto del concepto:
1. Candidatos: movimientos `Operativo` que el usuario no haya clasificado a mano.
2. Pareja válida: misma divisa, importes iguales y de signo contrario, cuentas distintas (banco o cuenta) y fechas a ≤ 3 días.
3. Solo se empareja si es **inequívoco**: cada movimiento tiene exactamente una pareja posible. Si hay varias candidatas (p. ej. dos pagos de 50 € y un ingreso de 50 €), no se toca ninguno y se deja al usuario.
4. Ambos lados pasan a `Traspaso`. Corre tras cada importación sobre **toda** la base, porque los dos extractos pueden importarse en días distintos.
5. Una reclasificación manual (`PATCH /movimientos/{id}/tipo`) queda marcada y la clasificación automática nunca la pisa.
6. Los textos inequívocos que ya existen (`traspaso`, `revolut**`, `cambio a …`) siguen marcando traspaso sin pareja. `Incoming/Outgoing transfer` **no** se marca por texto: puede ser un pago a un tercero (alquiler, un amigo) y ocultarlo falsearía los gastos. Esos casos solo se clasifican si aparece su pareja.

Fuera de alcance de esta fase: traspasos entre divisas distintas (importes no iguales), recibos, nómina y préstamos (fase 2), IA (descartada de momento).

## 5.1.b Clasificación automática: recibos, nómina, préstamos y terceros (hito 9, fase 2)

**Tipo del movimiento.** Se decide por una lista de **patrones de tipo** (texto → `Traspaso`, `Inversion`, `Extraordinario`) guardada en SQLite, con valores iniciales y editable desde la pestaña Reglas. Gana el patrón más largo. Préstamos e hipoteca no están en esa lista porque dependen del signo:
- Dinero que **entra** con "préstamo" o "hipoteca" → `Extraordinario` (no es un ingreso real).
- Cuota que **sale** → `Operativo`, categoría `Préstamo` (es un gasto fijo real; ocultarla falsearía el margen libre).

**Categoría.** Primero las reglas de categoría (por defecto se añaden `Préstamo` y `Transferencias y bizums`: `bizum`, `transferencia`, `incoming/outgoing transfer`, y las variantes con tilde de `nómina` e `interés`). Lo que siga sin categoría y pertenezca a una serie mensual estable (ya detectada por `analizar_recurrentes`) recibe `Nómina` si es ingreso o `Recibos` si es gasto. Nunca se pisa una categoría que venga de una regla o de una corrección manual.

**Reclasificar todo** (`POST /reclasificar`). Recalcula sobre todo lo ya importado, en este orden: tipo por patrones, traspasos emparejados, categorías por regla y categorías por recurrencia. Respeta lo fijado a mano (`tipo_manual`). Las categorías automáticas `Nómina` y `Recibos` se reevalúan en cada pasada, para que una regla nueva pueda sustituirlas. Se ejecuta también tras cada importación. Devuelve cuántos movimientos cambió en cada paso.

## 5.2 Resumen por periodo

Toda cifra del resumen dice a qué periodo corresponde. El periodo se elige por **año** y, opcionalmente, **mes** (o "todo el histórico"). Abre en el año en curso si tiene datos; si aún no (p. ej. enero antes de importar), en el último año con datos. Cada año anterior queda consultable en el selector con sus datos intactos. La gráfica mensual muestra los meses del año elegido. La tabla de recurrentes sigue siendo de todo el histórico y así lo indica.

## 5.3 Mes al que pertenece un movimiento

Por defecto un movimiento cuenta en el mes de su fecha bancaria. Caso típico: la nómina de noviembre cobrada el 1 de diciembre descuadra los dos meses. Cada movimiento admite un **mes imputado** que el usuario fija a mano desde Movimientos:
- La fecha bancaria no cambia, así que la deduplicación al reimportar no se ve afectada.
- A efectos de resumen, gráfica, metas, sugerencias y filtros de periodo, el movimiento cuenta con fecha **el último día del mes imputado**. Se elige el último día y no el mismo día del mes porque una nómina cobrada a final de mes y otra cobrada el día 1 del siguiente, imputada al anterior, quedan a ~30 días y siguen formando una serie mensual (el mismo día del mes las pondría a 1 día y rompería la detección de recurrentes).
- Imputar al mismo mes de la fecha bancaria equivale a quitar la imputación.
- La lista de movimientos muestra la fecha bancaria y una marca con el mes imputado.
- Endpoint: `PATCH /movimientos/{id}/mes` con `{"mes": "2026-11"}` o `{"mes": null}` para quitarla.

## 6. Criterios de calidad
- TDD en `nucleo`: cada regla, parser y cálculo con tests, incluidos casos límite (importes negativos, divisas, filas rotas, duplicados, meses de 28/29/30/31 días).
- `cargo clippy` y `cargo fmt` limpios.
- Ningún `unwrap()` en código que procese datos de entrada.
- Mensajes de error comprensibles, en español.
- Accesibilidad básica y contraste correcto en el frontend.
- Copia de seguridad: un comando que copia la base de datos a una carpeta elegida por el usuario (`servidor backup <carpeta>`).

---

## 7. Notas para contribuidores
1. Usa siempre `fixtures/` sintéticos para desarrollar y probar; nunca incluyas archivos reales en el repositorio.
2. Ejecuta `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings` y `cargo fmt --all -- --check` antes de abrir un Pull Request.
3. Documenta decisiones arquitectónicas relevantes en `docs/decisiones.md`.
