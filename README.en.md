# finanzas · Stibios

<p>
  <a href="README.md">🇪🇸 Español</a> · <strong>🇬🇧 English</strong>
</p>

**100% local, privacy-first personal finance tool** written in **Rust** (`axum` + `rusqlite`) and **React + TypeScript** (embedded directly into the binary via `rust-embed`).

Your bank statements **never leave your machine**: no cloud, no third-party accounts, no telemetry, and bound strictly to `127.0.0.1`.

![finanzas · Stibios — Your real finances, without leaving your computer](docs/capturas/00_hero_linkedin_readme.png)

<details>
<summary>More screenshots (Overview, Multi-bank breakdown, Goals & Suggestions)</summary>

| Overview & Monthly Margin | Multi-bank Breakdown |
| :---: | :---: |
| ![Overview](docs/capturas/01_resumen_margen.png) | ![Multi-bank](docs/capturas/02_multibanco_limpio.png) |
| **Savings Goals & Projections** | **Explainable Suggestions** |
| ![Goals](docs/capturas/03_metas_ahorro.png) | ![Suggestions](docs/capturas/04_sugerencias_cta.png) |

</details>

---

## Features

- **Multi-bank import with idempotent deduplication:** normalizes statements from **Revolut** (`.csv` EN/ES), **BBVA** (`.csv` and `.xlsx`), and **Trade Republic** (`.pdf` and `.csv`) into a single transaction model. Re-importing the same file never creates duplicates.
- **Real financial map:** separates **operating** cashflow from **internal transfers**, **investments** (`Buy/Sell trade`), and **extraordinary** items (loans, one-off windfalls) so your savings rate and monthly spending stay accurate.
- **"What can I afford?" (free monthly margin):** computes your true monthly headroom in exact integer cents (`i64`, zero floating-point rounding) after subtracting recurring fixed expenses and goal contributions.
- **Rule-based categorization + manual learning:** editable substring rules plus 1-click inline edits in **Movimientos** that remember your choice for future imports.
- **Recurring detection, goals & explainable suggestions:** identifies monthly subscriptions and bills, projects savings goals ("on track in N months"), and produces auditable insights backed by exact figures.
- **Consistent local backups:** built-in CLI subcommand powered by SQLite `VACUUM INTO`.

---

## Privacy Guarantees

- Binds strictly to `127.0.0.1` with **no CORS**.
- Zero external network calls (no external fonts, no analytics, no telemetry).
- Your real SQLite database lives outside the repository (`~/Library/Application Support/finanzas/finanzas.db` on macOS, configurable via `FINANZAS_DATA_DIR`).
- Logs never print amounts, descriptions, or IBANs (only paths and row counts).
- Ships with an automated anti-leak test (`crates/nucleo/tests/sin_fugas.rs`); development and demos use synthetic `fixtures/` exclusively.

---

## Requirements

- [Rust](https://www.rust-lang.org/tools/install) (edition 2024)
- [Node.js](https://nodejs.org/) 20+ and `npm`

---

## Quick Start

```bash
# 1. Build the React frontend (outputs web/dist, embedded into the Rust binary)
cd web
npm install
npm run build
cd ..

# 2. Run the app (automatically opens http://127.0.0.1:3000 on macOS)
cargo run --release -p servidor
```

### Try with synthetic demo data (`fixtures/`) without touching your real database

```bash
FINANZAS_DATA_DIR=/tmp/finanzas-demo cargo run -p servidor
```

Open the **Importar** tab and drop the synthetic files from `fixtures/`:
- `fixtures/revolut_ejemplo.csv`
- `fixtures/bbva_ejemplo.csv`
- `fixtures/trade_republic_ejemplo.csv`

---

## Headless / CLI Usage & Backups

```bash
# Start only the local API on 127.0.0.1:3000 without opening a browser
FINANZAS_NO_BROWSER=1 cargo run --release -p servidor

# Import a statement via curl
curl -sS -X POST --data-binary @/path/to/statement.csv "http://127.0.0.1:3000/importar?banco=revolut"

# Query summary and suggestions
curl -sS "http://127.0.0.1:3000/resumen"
curl -sS "http://127.0.0.1:3000/sugerencias"

# Create a consistent SQLite backup in a target directory
cargo run --release -p servidor -- backup ~/Desktop/finanzas-backups
```

Optional environment variables:
- `FINANZAS_DATA_DIR`: directory where `finanzas.db` is stored.
- `FINANZAS_PORT`: local port on `127.0.0.1` (default: `3000`).
- `FINANZAS_NO_BROWSER=1`: disables automatically opening the browser on startup.

---

## Architecture

```text
finanzas/
├── crates/
│   ├── nucleo/          # Pure domain logic (no HTTP/SQLite): Dinero(i64), importers, rules, recurring, goals, summary & suggestions
│   └── servidor/        # Thin server layer: axum on 127.0.0.1, SQLite (rusqlite), embedded UI (rust-embed)
├── web/                 # Vite + React + TypeScript frontend (zero external calls)
├── fixtures/            # 100% synthetic statements for tests and demos
└── docs/
    ├── spec.md          # Functional specification & milestones
    └── decisiones.md    # Architecture Decision Records (ADRs)
```

### Adding a New Bank

Each bank implements the `Importador` trait in `crates/nucleo/src/importadores/` and returns a `ResultadoImportacion` (normalized transactions + per-row errors without aborting the file). To add your bank, create a new module with a synthetic fixture in `fixtures/` and unit/integration tests.

### Optional AI Spending Assistant (OpenAI-compatible)

All financial calculations are performed deterministically in Rust using integer cents. Optionally — and **disabled by default** (zero external calls) — you can enable the **Asistente** tab to ask questions about your spending and goals using any `/v1/chat/completions`-compatible provider. Only anonymized aggregated totals are sent (never raw statements, merchant names, or IBANs):

```bash
# Option A: 100% local with Ollama (or LM Studio / llama.cpp)
FINANZAS_LLM_URL="http://127.0.0.1:11434/v1" \
FINANZAS_LLM_MODEL="llama3.2:3b" \
cargo run --release -p servidor

# Option B: External OpenAI-compatible API (e.g., Google Gemini API, no local model download)
FINANZAS_LLM_URL="https://generativelanguage.googleapis.com/v1beta/openai" \
FINANZAS_LLM_MODEL="gemini-flash-lite-latest" \
FINANZAS_LLM_API_KEY="YOUR_KEY_HERE" \
cargo run --release -p servidor
```

You can also place these variables in a local `.env` file (see `.env.example`; `.env` is strictly gitignored).

---

## Tests & Quality Checks

```bash
cd web && npm run build && cd ..
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

---

## Turnkey Setup & Custom Banks

Prefer a hands-off installation on your Mac/PC or private VPS (with secure remote access via Tailscale) or need a custom bank importer? Visit [stibios.com](https://www.stibios.com/).

---

## License

[MIT](LICENSE)
