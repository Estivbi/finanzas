# finanzas · Stibios

<p>
  <strong>🇪🇸 Español</strong> · <a href="README.en.md">🇬🇧 English</a>
</p>

Herramienta **100% local y privada** de finanzas personales escrita en **Rust** (`axum` + `rusqlite`) y **React + TypeScript** (embebido en el binario con `rust-embed`).

Tus extractos bancarios **nunca salen de tu equipo**: sin nube, sin cuentas externas, sin telemetría y escuchando únicamente en `127.0.0.1`.

![finanzas · Stibios — Tus finanzas reales, sin salir de tu PC](docs/capturas/00_hero_linkedin_readme.png)

<details>
<summary>Ver más capturas (Resumen, Multibanco, Metas y Sugerencias)</summary>

| Resumen y margen libre | Multibanco y desglose |
| :---: | :---: |
| ![Resumen](docs/capturas/01_resumen_margen.png) | ![Multibanco](docs/capturas/02_multibanco_limpio.png) |
| **Metas y proyecciones** | **Sugerencias explicables** |
| ![Metas](docs/capturas/03_metas_ahorro.png) | ![Sugerencias](docs/capturas/04_sugerencias_cta.png) |

</details>

---

## Qué hace

- **Importación multimarca con deduplicación idempotente:** normaliza extractos de **Revolut** (`.csv` ES/EN), **BBVA** (`.csv` y `.xlsx`) y **Trade Republic** (`.pdf` y `.csv`) a un único modelo de movimiento. Volver a importar el mismo archivo no crea duplicados.
- **Mapa financiero real:** separa movimientos **operativos** de **traspasos** entre cuentas propias, **inversiones** (`Buy/Sell trade`) y **extraordinarios** (préstamos, compras puntuales) para que la tasa de ahorro y el flujo mensual sean reales.
- **¿Qué me puedo permitir? (margen libre mensual):** calcula en céntimos enteros (`i64`, sin `f64`) tu margen libre tras descontar gastos fijos recurrentes y aportaciones a metas.
- **Categorización por reglas + aprendizaje manual:** reglas editables por subcadena y corrección inline en **Movimientos** que recuerda tu elección para futuras importaciones.
- **Recurrentes, metas y sugerencias explicables:** detecta suscripciones y recibos mensuales, proyecta metas ("llegas en N meses") y genera sugerencias auditables respaldadas por cifras exactas.
- **Copia de seguridad consistente:** subcomando local usando `VACUUM INTO` de SQLite.

---

## Garantías de privacidad

- Escucha exclusivamente en `127.0.0.1` y **no abre CORS**.
- Cero llamadas a servicios externos (ni fuentes externas, ni analítica, ni telemetría).
- La base de datos real se guarda fuera del repositorio (`~/Library/Application Support/finanzas/finanzas.db` en macOS, configurable con `FINANZAS_DATA_DIR`).
- Los logs nunca imprimen importes, conceptos ni IBAN (solo rutas y recuentos).
- Incluye test automatizado anti-fuga (`crates/nucleo/tests/sin_fugas.rs`) y trabaja en desarrollo solo con `fixtures/` sintéticos.

---

## Requisitos

- [Rust](https://www.rust-lang.org/tools/install) (edition 2024)
- [Node.js](https://nodejs.org/) 20+ y `npm`

---

## Instalación y arranque rápido

```bash
# 1. Compilar el frontend React (genera web/dist, que Rust embebe en el binario)
cd web
npm install
npm run build
cd ..

# 2. Arrancar la aplicación (abre automáticamente http://127.0.0.1:3000 en macOS)
cargo run --release -p servidor
```

### Probar con datos de ejemplo (`fixtures/`) sin tocar tu base de datos real

```bash
FINANZAS_DATA_DIR=/tmp/finanzas-demo cargo run -p servidor
```

En la pestaña **Importar**, carga los archivos sintéticos de `fixtures/`:
- `fixtures/revolut_ejemplo.csv`
- `fixtures/bbva_ejemplo.csv`
- `fixtures/trade_republic_ejemplo.csv`

---

## Uso desde terminal (sin abrir navegador) y copias de seguridad

```bash
# Levantar solo la API en 127.0.0.1:3000 sin abrir navegador
FINANZAS_NO_BROWSER=1 cargo run --release -p servidor

# Importar un extracto con curl
curl -sS -X POST --data-binary @/ruta/al/extracto.csv "http://127.0.0.1:3000/importar?banco=revolut"

# Consultar resumen y sugerencias
curl -sS "http://127.0.0.1:3000/resumen"
curl -sS "http://127.0.0.1:3000/sugerencias"

# Crear una copia de seguridad consistente en la carpeta que elijas
cargo run --release -p servidor -- backup ~/Desktop/backups-finanzas
```

Variables de entorno opcionales:
- `FINANZAS_DATA_DIR`: carpeta donde guardar `finanzas.db`.
- `FINANZAS_PORT`: puerto local en `127.0.0.1` (por defecto `3000`).
- `FINANZAS_NO_BROWSER=1`: desactiva la apertura automática del navegador.

---

## Arquitectura

```text
finanzas/
├── crates/
│   ├── nucleo/          # Lógica pura (sin HTTP ni SQLite): Dinero(i64), importadores, reglas, recurrentes, metas, resumen y sugerencias
│   └── servidor/        # Capa fina: axum en 127.0.0.1, SQLite (rusqlite) y frontend embebido (rust-embed)
├── web/                 # Frontend Vite + React + TypeScript (sin llamadas externas)
├── fixtures/            # Extractos 100% inventados para tests y demos
└── docs/
    ├── spec.md          # Especificación funcional y hitos
    └── decisiones.md    # Registro de decisiones de arquitectura (ADR)
```

### Añadir un nuevo banco

Cada banco implementa el trait `Importador` en `crates/nucleo/src/importadores/` y devuelve `ResultadoImportacion` (movimientos normalizados + errores por fila sin abortar el archivo). Puedes añadir soporte para tu banco creando un nuevo módulo con su fixture sintético en `fixtures/` y sus tests TDD.

### Asistente conversacional de gastos (IA opcional, OpenAI-compatible)

Todos los cálculos financieros los realiza Rust en céntimos enteros. De forma **opcional y desactivada por defecto** (0 llamadas externas), puedes activar la pestaña **Asistente** para conversar sobre tus gastos y metas conectando cualquier proveedor compatible con `/v1/chat/completions` (solo recibe cifras agregadas anónimas, nunca extractos crudos ni IBANs):

```bash
# Opción A: 100% local con Ollama (o LM Studio / llama.cpp)
FINANZAS_LLM_URL="http://127.0.0.1:11434/v1" \
FINANZAS_LLM_MODEL="llama3.2:3b" \
cargo run --release -p servidor

# Opción B: API externa OpenAI-compatible (ej. Google Gemini API, sin descargar modelos)
FINANZAS_LLM_URL="https://generativelanguage.googleapis.com/v1beta/openai" \
FINANZAS_LLM_MODEL="gemini-flash-lite-latest" \
FINANZAS_LLM_API_KEY="TU_CLAVE_AQUI" \
cargo run --release -p servidor
```

---

## Tests y calidad

```bash
cd web && npm run build && cd ..
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

---

## Instalación asistida y bancos a medida

¿Prefieres que te lo dejemos instalado y configurado en tu Mac/PC o VPS privado (con acceso seguro desde móvil vía Tailscale) o necesitas añadir tu banco? Visita [stibios.com](https://www.stibios.com/).

---

## Licencia

[MIT](LICENSE)
