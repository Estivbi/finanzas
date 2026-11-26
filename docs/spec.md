# Finanzas personales (uso privado) · Especificación

Herramienta local para llevar ingresos y gastos de BBVA, Trade Republic y Revolut, con metas (compra de un coche) y sugerencias de ahorro. Uso personal de Carol. No se vende y los datos no salen del Mac.

Nombre de trabajo: `finanzas` (dentro de su marca personal Stibios, que no es una empresa).

---

## 1. Reglas

Las reglas de privacidad, forma de trabajar y explicación de decisiones viven en `AGENTS.md` y en `.agents/rules/`, que Antigravity carga solo. Este documento es la especificación: qué se construye, cómo y en qué orden.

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

### Decisiones de diseño (cada una se explica a Carol al implementarla)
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

## 4. Formatos de entrada (por verificar con exportaciones reales de Carol)

| Banco | Formato probable | Cosas a vigilar |
|---|---|---|
| BBVA | Excel (.xlsx) o CSV desde la web | Cabeceras con texto previo, fechas dd/mm/aaaa, coma decimal, codificación |
| Revolut | CSV | Varias divisas, estados (completado, pendiente), comisiones en columna aparte |
| Trade Republic | PDF de extracto o CSV de movimientos | **Formato sin verificar.** Si solo hay PDF, se decide aparte (extracción de texto) o se introduce a mano |

Acción previa de Carol: exportar un archivo real de cada banco, **anonimizarlo** (cambiar nombres, IBAN y conceptos personales) y usarlo solo para fijar la estructura de las columnas. El agente trabaja con la versión anonimizada o con una réplica inventada con las mismas columnas. Esos archivos van a `fixtures/`, nunca los originales.

---

## 5. Hitos

Cada hito termina con tests en verde, resumen de decisiones y OK de Carol.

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
| 8 (opcional) | Ollama local para redactar sugerencias | Texto natural, sin enviar nada fuera |

---

## 6. Criterios de calidad
- TDD en `nucleo`: cada regla, parser y cálculo con tests, incluidos casos límite (importes negativos, divisas, filas rotas, duplicados, meses de 28/29/30/31 días).
- `cargo clippy` y `cargo fmt` limpios.
- Ningún `unwrap()` en código que procese datos de entrada.
- Mensajes de error comprensibles, en español.
- Accesibilidad básica y contraste correcto en el frontend.
- Copia de seguridad: un comando que copia la base de datos a una carpeta elegida por Carol.

---

## 7. Pendiente de Carol antes de empezar
1. Exportar y anonimizar un archivo de cada banco (en especial confirmar qué ofrece Trade Republic).
2. Decidir los datos de la meta del coche: importe, fecha aproximada y entrada disponible. Pueden ser ficticios en desarrollo.
3. Confirmar si quiere modelo local (Ollama) o dejarlo para el final.
4. Comprobar que el disco del Mac tiene sitio: la base de datos es pequeña, pero compilar Rust ocupa varios GB en `target/`.
