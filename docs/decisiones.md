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

---

## 0002 - Parseo decimal exacto, huella determinista y dependencias del Hito 1
- **Fecha:** 2026-11-27
- **Estado:** Aceptada
- **Contexto:** El Hito 1 introduce el modelo monetario (`Dinero`, `Movimiento`), el importador CSV de Revolut y la deduplicación entre importaciones.
- **Decisión:**
  - `Dinero(i64)` parsea decimales carácter a carácter con aritmética `checked_*`, rechazando más de 2 decimales y sin pasar jamás por `f64`.
  - La comisión de Revolut (`Fee`) se conserva en `Movimiento::comision` en lugar de netearse silenciosamente en `importe`.
  - La huella de deduplicación es una clave canónica en texto (`banco|cuenta|YYYY-MM-DD|centimos|divisa|concepto_norm|ocurrencia`) con contador de ocurrencia por lote, sin crates de hash.
  - Se añaden únicamente `csv` (`1.x`) y `chrono` (`0.4`, `default-features = false, features = ["std"]`) en `nucleo`. Se omiten `thiserror`, `serde` y `clap` hasta que sean necesarios.
- **Alternativas descartadas:**
  - *`str::split(',')` manual:* Frágil ante conceptos con comas entrecomilladas.
  - *`DefaultHasher` de `std`:* No es estable entre ejecuciones ni versiones de Rust; no sirve para persistir huellas en SQLite en el Hito 3.
  - *`sha2`/`blake3`:* Dependencia innecesaria cuando la clave canónica ya es única, legible en tests y válida como índice `UNIQUE` en SQLite.
  - *`thiserror` y `clap` en Hito 1:* Añaden proc-macros y tiempo de compilación para un único tipo de error y un único argumento posicional opcional.
- **Consecuencias:** Núcleo determinista, sin `unwrap()` en el parseo de entrada, errores libres de datos sensibles y compilación rápida (~1 s).

---

## 0003 - Importadores BBVA y Trade Republic, formato europeo y aplazamiento de xlsx/PDF
- **Fecha:** 2026-11-27
- **Estado:** Aceptada
- **Contexto:** El Hito 2 unifica los tres bancos (`Revolut`, `BBVA`, `Trade Republic`) en un mismo modelo `Movimiento` antes de contar con exportaciones reales anonimizadas.
- **Decisión:**
  - Añadir `Dinero::parsear_europeo` validando estrictamente grupos de 3 dígitos tras cada `.` de miles antes de delegar en `parsear_decimal(..., ',')`.
  - En `ImportadorBbva`, localizar dinámicamente la línea de cabecera saltando líneas previas de metadatos y conservando el número de línea físico real del archivo para `ErrorFila`.
  - En `ImportadorTradeRepublic`, usar plantilla CSV estándar (`Date,Type,Description,Amount,Currency`) con `cuenta = "Efectivo"` y cabeceras centralizadas en constantes.
  - Mantener cero dependencias nuevas en este hito.
- **Alternativas descartadas:**
  - *Eliminar `.` sin validar agrupación de miles:* Corrompería en silencio un importe anglosajón (`-18.90` -> `-189000` céntimos).
  - *Añadir `calamine` (`.xlsx`) o extractor PDF de antemano:* Sobreingeniería especulativa mientras no se confirmen los formatos reales de exportación.
- **Consecuencias:** Los tres bancos comparten el mismo modelo, deduplicación y suite de tests sin añadir peso de compilación; adaptar cabeceras reales o añadir un lector `.xlsx` después queda encapsulado en cada importador.

---

## 0004 - Persistencia SQLite con `rusqlite` y API local con `axum` (Hito 3)
- **Fecha:** 2026-11-27
- **Estado:** Aceptada
- **Contexto:** El Hito 3 requiere guardar movimientos de forma duradera fuera del repositorio y exponer los endpoints `POST /importar`, `GET /movimientos` y `GET /resumen` solo en `127.0.0.1`.
- **Decisión:**
  - `rusqlite` con feature `bundled` y migraciones versionadas mediante `PRAGMA user_version` (cero dependencias de migración).
  - Deduplicación atómica en SQLite mediante `huella TEXT NOT NULL UNIQUE` e `INSERT OR IGNORE` dentro de una única transacción por lote.
  - `axum` (solo `http1`, `json`, `query`, `tokio`) sobre `Arc<Mutex<Almacen>>`, enlazado únicamente a `127.0.0.1` y sin cabeceras CORS.
  - `POST /importar?banco=...` recibe el CSV como cuerpo raw (`Bytes`) en lugar de `multipart/form-data`.
  - Cálculo puro de `Resumen` en `nucleo::resumen`, separando siempre por divisa y calculando la tasa de ahorro en aritmética entera (`i128` -> `Option<i64>`).
- **Alternativas descartadas:**
  - *`sqlx` o pool `r2d2`:* Complejidad y tiempo de compilación innecesarios para una app local monousuario.
  - *`multipart/form-data` + `tower-http`:* Añaden dependencias y superficie innecesaria cuando `curl --data-binary` y `fetch` envían el cuerpo directo.
  - *`tracing` / `tracing-subscriber` en Hito 3:* `eprintln!` con recuentos y rutas es suficiente sin meter otra capa de configuración.
- **Consecuencias:** Binario autocontenido con SQLite embebido, tests en memoria rápidos y API local minimalista libre de fugas de datos sensibles en logs.

---

## 0005 - Categorización por subcadena normalizada y corrección manual recordada (Hito 4)
- **Fecha:** 2026-11-27
- **Estado:** Aceptada
- **Contexto:** El Hito 4 introduce categorización por reglas editables, correcciones manuales que se recuerdan en futuras importaciones y desglose por categoría en los resúmenes.
- **Decisión:**
  - Categorización determinista por subcadena sobre `normalizar_concepto`, resolviendo empates por `(prioridad DESC, longitud_patron DESC)` sin añadir el crate `regex`.
  - Jerarquía de prioridades: reglas iniciales (`0`), reglas de usuario (`10`), correcciones manuales recordadas (`100`).
  - Mantener `nucleo::Movimiento` sin `id` de base de datos, envolviéndolo en `MovimientoPersistido { id, #[serde(flatten)] movimiento }` dentro de `servidor`.
  - Migración SQLite `user_version` v1 → v2 añadiendo `movimientos.categoria` y tabla `reglas` precargada con `reglas_por_defecto()`.
- **Alternativas descartadas:**
  - *Motor `regex`:* Sobreingeniería para nombres de comercios personales; añade compilación y posibles errores de sintaxis al editar reglas.
  - *Añadir `id: Option<i64>` en `nucleo::Movimiento`:* Acoplaría el dominio puro a detalles de SQLite.
- **Consecuencias:** Cero dependencias nuevas, reglas predecibles y editables en caliente, y aprendizaje automático de correcciones manuales en futuras importaciones.

---

## 0006 - Recurrentes mensuales y proyección de metas en aritmética entera (Hito 5)
- **Fecha:** 2026-11-27
- **Estado:** Aceptada
- **Contexto:** El Hito 5 añade detección de gastos/ingresos recurrentes y metas de ahorro con proyección temporal ("llegas a la meta en N meses").
- **Decisión:**
  - Detectar recurrentes mensuales exigiendo ≥ 2 ocurrencias con intervalos de 25 a 35 días (cubre meses de 28/29/30/31 días y desplazamientos de fin de semana) y variación de importe ≤ 10% respecto a la media en aritmética entera.
  - Calcular proyecciones de metas en céntimos con división entera techo (`ceil`) y `NaiveDate::checked_add_months`, inyectando `hoy: NaiveDate` en `nucleo` para pruebas deterministas y leyendo `SystemTime` en `servidor` sin activar la feature `clock` de `chrono`.
  - Migración SQLite `user_version` v2 → v3 añadiendo la tabla `metas` con upsert por `nombre`.
- **Alternativas descartadas:**
  - *Detección de periodicidades arbitrarias o clustering:* Complejidad innecesaria cuando casi todos los recibos y suscripciones personales son mensuales.
  - *Cálculo con `f64` para meses/aportaciones:* Rompe la invariante de precisión entera y puede infraestimar cuotas mensuales.
- **Consecuencias:** Cero dependencias nuevas, cálculos exactos y explicables, y comportamiento probado en años bisiestos y meses de 28/29/30/31 días.

---

## 0007 - Frontend React embebido con `rust-embed` y cero dependencias de UI externas (Hito 6)
- **Fecha:** 2026-11-27
- **Estado:** Aceptada
- **Contexto:** El Hito 6 requiere una interfaz web local para operar toda la herramienta y servirla desde el propio binario Rust con `cargo run`.
- **Decisión:**
  - Frontend mínimo en `web/` con Vite + React + TypeScript estricto (`strict: true`), sin `react-router-dom`, sin Tailwind, sin librerías de gráficas externas y sin fuentes ni CDNs de terceros.
  - Embeber `web/dist` con `rust-embed` (`features = ["debug-embed"]`) y un mapa MIME mínimo por extensión en `servidor::estaticos`, evitando `mime_guess`.
  - Apertura automática del navegador en macOS con `std::process::Command::new("open")` (desactivable con `FINANZAS_NO_BROWSER=1`), sin crate `open`.
  - Proxy de Vite en desarrollo hacia `http://127.0.0.1:3000` para no abrir CORS en el servidor Rust.
- **Alternativas descartadas:**
  - *Servir `web/dist` desde disco con `tower-http::ServeDir`:* Rompe la portabilidad de binario único autocontenido.
  - *Añadir Recharts/Chart.js o Tailwind:* Sobreingeniería y peso JS innecesario para barras proporcionales por categoría y progreso de metas.
- **Consecuencias:** `cargo run -p servidor` levanta la API y el frontend completo en `http://127.0.0.1:3000` sin Node en ejecución ni llamadas externas; requiere `npm run build` en `web/` antes de compilar si se modifica el frontend.

---

## 0008 - Sugerencias de ahorro explicables y copia de seguridad con `VACUUM INTO` (Hito 7)
- **Fecha:** 2026-11-27
- **Estado:** Aceptada
- **Contexto:** El Hito 7 añade sugerencias de ahorro auditables y un comando sencillo de copia de seguridad de la base de datos local.
- **Decisión:**
  - Implementar tres reglas puras en `nucleo::sugerencias` (desvío por categoría ≥ 20% y ≥ 10 €, suma anual de gastos recurrentes y simulación sobre metas), devolviendo siempre `evidencia: Vec<String>` con las cifras exactas que las respaldan.
  - Implementar la copia de seguridad (`servidor backup <carpeta>`) con `VACUUM INTO ?1` de SQLite en lugar de `std::fs::copy`.
- **Alternativas descartadas:**
  - *Delegar cálculos en un LLM:* Rompe la regla de privacidad/fiabilidad; los números los calcula siempre Rust.
  - *`std::fs::copy` directo sobre `finanzas.db`:* En modo WAL puede producir copias inconsistentes si hay transacciones sin checkpoint en `-wal`.
- **Consecuencias:** Cero dependencias nuevas, sugerencias 100% explicables listas para redactarse opcionalmente en el Hito 8 y copias de seguridad íntegras en un solo archivo.

---

## 0009 - Soporte binario `.xlsx` (BBVA) y `.pdf` (Trade Republic) mediante magic bytes
- **Fecha:** 2026-11-27
- **Estado:** Aceptada
- **Contexto:** Tras probar con exportaciones reales, BBVA puede entregar Excel (`.xlsx`) además de `.csv` y Trade Republic entrega extractos en `.pdf`.
- **Decisión:**
  - Añadir `calamine` (`dates`, sin features innecesarias) en `nucleo` para leer `.xlsx` en `ImportadorBbva` detectando `PK\x03\x04`.
  - Añadir `pdf-extract` en `nucleo` para extraer texto PDF en memoria en `ImportadorTradeRepublic` detectando `%PDF-`.
  - Enviar el archivo como `ArrayBuffer` (`application/octet-stream`) desde `VistaImportar.tsx` y ampliar el límite del cuerpo de `POST /importar` a 10 MiB.
- **Alternativas descartadas:**
  - *Conversión manual a CSV o invocación a `pdftotext` externo:* Rompería la experiencia de binario autocontenido.
  - *Cambiar el contrato HTTP a `multipart/form-data`:* Innecesario cuando el endpoint ya recibe `Bytes` raw y los formatos se distinguen de forma inequívoca por sus magic bytes.
- **Consecuencias:** La web y `curl --data-binary` aceptan `.csv`, `.xlsx` y `.pdf` de forma transparente sin cambiar endpoints ni dependencias del sistema.

---

## 0010 - Mapa financiero real (`TipoMovimiento` y capacidad mensual libre)
- **Fecha:** 2026-11-27
- **Estado:** Aceptada
- **Contexto:** Sumar todos los movimientos bancarios sin distinguir naturaleza inflaba ingresos/gastos reales con préstamos, traspasos entre bancos propios y compraventas de acciones (`Buy trade`/`Sell trade`).
- **Decisión:**
  - Introducir `TipoMovimiento` (`operativo`, `traspaso`, `inversion`, `extraordinario`) en `nucleo::modelo`, con inferencia inicial en `reglas::inferir_tipo_movimiento` y reclasificación manual en 1 clic vía `PATCH /movimientos/{id}/tipo`.
  - Restringir ingresos reales, gastos reales, tasa de ahorro, recurrentes, ahorro medio de metas y sugerencias exclusivamente a `Operativo`, mostrando `excluidos` aparte.
  - Calcular `CapacidadMensual` en céntimos enteros (`ingresos_medios - gastos_fijos - aportacion_metas = margen_libre_mensual`).
  - Migración SQLite `user_version` v3 → v4 con clasificación retroactiva de los movimientos ya existentes.
- **Alternativas descartadas:**
  - *Borrar movimientos no operativos:* Perdería trazabilidad y rompería la deduplicación idempotente al reimportar.
  - *Categorías mágicas como filtro de exclusión:* Mezclaría clasificación de gasto con naturaleza contable del flujo.
- **Consecuencias:** La foto mensual refleja con exactitud cuánto se gana, cuánto se gasta y qué margen libre queda cada mes, manteniendo cero dependencias nuevas.

---

## 0011 - Asistente conversacional OpenAI-compatible desactivado por defecto (Hito 8)
- **Fecha:** 2026-11-27
- **Estado:** Aceptada
- **Contexto:** Se desea poder conversar con un LLM sobre control de gastos y metas sin acoplar el proyecto a un único motor (permitiendo tanto Ollama/LM Studio local como Gemini/OpenAI API en la nube) y manteniendo el modo offline por defecto.
- **Decisión:**
  - Generar en `nucleo::contexto_ia` un contexto textual compacto con **solo cifras agregadas ya calculadas** (capacidad mensual, categorías, recurrentes, metas y sugerencias), excluyendo extractos crudos, nombres personales e IBANs.
  - Añadir `reqwest` (`json`, `rustls-tls`) únicamente en `servidor` para hablar con `{FINANZAS_LLM_URL}/chat/completions` con timeout de 30 s e historial acotado a 10 turnos.
  - Si `FINANZAS_LLM_URL` no está definida, la IA permanece desactivada (0 llamadas salientes).
- **Alternativas descartadas:**
  - *Acoplar a la API propietaria de Ollama o a un SDK externo de Node:* Restringiría proveedores o rompería el binario único.
  - *Enviar filas crudas de movimientos al LLM:* Expondría datos sensibles innecesariamente y permitiría al modelo inventar sumas.
- **Consecuencias:** Compatible con cualquier proveedor OpenAI-compatible local o en nube, privacidad preservada por defecto y `nucleo` 100% libre de red.

---

## 0012 - Emparejado de traspasos entre cuentas propias (Hito 9, fase 1)
- **Fecha:** 2026-12-18
- **Estado:** Propuesta
- **Contexto:** Un traspaso entre BBVA, Revolut o Trade Republic aparece como ingreso en una cuenta y gasto en otra. La inferencia por texto (`inferir_tipo_movimiento`) no lo detecta si el concepto no lo dice, y los ingresos de un mes salían inflados.
- **Decisión:**
  - Nuevo módulo puro `nucleo::traspasos` que empareja movimientos de importe opuesto entre cuentas distintas en una ventana de 3 días, solo si la pareja es inequívoca.
  - Se ejecuta tras cada importación sobre toda la base (los extractos pueden llegar en días distintos).
  - Nueva columna `tipo_manual` (migración v5): lo que el usuario reclasifica a mano nunca lo pisa el automático.
- **Alternativas descartadas:**
  - *Solo texto del concepto:* depende de cómo redacte cada banco y falla en silencio.
  - *Emparejado voraz por fecha más cercana:* clasificaría gastos reales como traspaso cuando coinciden importes. Se prefiere no clasificar a clasificar mal, porque el usuario puede corregir a mano pero no ve lo que se clasificó mal sin avisar.
- **Consecuencias:** Menos ingresos y gastos falsos sin IA ni dependencias. Límite conocido: no cubre traspasos con cambio de divisa ni importes que difieran por comisión.



---

## 0013 - Resumen por periodo con etiqueta explícita (año en curso por defecto)
- **Fecha:** 2026-12-18
- **Estado:** Propuesta
- **Contexto:** El resumen sumaba todo el histórico cargado sin decirlo. "Ingresos reales: 7.113,72 €" parecía el dato de un mes cuando eran varios, y con el cambio de año los datos de 2026 se mezclarían con los de 2027.
- **Decisión:**
  - Selector de año y mes en `VistaResumen`; por defecto el año en curso (o el último con datos). Cada tarjeta lleva la etiqueta de su periodo.
  - Lógica pura en `web/src/periodo.ts`, probada con `node --test` (Node ≥ 22.6, `--experimental-strip-types`). Cero dependencias nuevas; el script `npm test` es lo único añadido.
  - Cada resumen se guarda con la clave del periodo que lo generó y solo se pinta si coincide con el periodo activo, para no mostrar cifras de un periodo bajo la etiqueta de otro mientras carga.
  - Los tests se excluyen del `tsc` del bundle (`tsconfig.json`) en lugar de instalar `@types/node`.
- **Alternativas descartadas:**
  - *Añadir Vitest:* dependencia de desarrollo con árbol grande para probar cuatro funciones puras.
  - *Calcular el periodo en el backend:* `/resumen` ya acepta `desde` y `hasta`; no hacía falta tocarlo.
- **Consecuencias:** Ninguna cifra es ambigua y los años pasados se archivan solos. Deuda: `npm test` usa una opción experimental de Node; si cambia, hay que ajustar el script. Las tablas de recurrentes siguen siendo de todo el histórico.

---

## 0014 - Clasificación automática: patrones de tipo editables, préstamos por signo y recurrencia (Hito 9, fase 2)
- **Fecha:** 2026-12-18
- **Estado:** Propuesta
- **Contexto:** Tras el emparejado de traspasos seguían contando como ingreso las transferencias de terceros, la nómina no se categorizaba (la regla `nomina` no casa con "nómina" porque la normalización no quita tildes) y cualquier "préstamo" se excluía del flujo, ocultando cuotas que sí se pagan. Los textos de tipo estaban fijos en el código.
- **Decisión:**
  - `PatronTipo` y `clasificar_tipo` en `nucleo::reglas`; los patrones viven en la tabla `patrones_tipo` (migración v6, con valores iniciales) y se editan desde la pestaña Reglas. Gana el patrón más largo.
  - Préstamo/hipoteca dependen del signo: lo que entra es `Extraordinario`; la cuota que sale es gasto `Operativo` con categoría `Préstamo`.
  - Reglas de categoría nuevas por defecto: `Préstamo`, `Transferencias y bizums` y variantes con tilde de nómina e interés (la normalización no se toca: forma parte de la huella de deduplicación).
  - Series mensuales estables sin categoría reciben `Nómina` o `Recibos`. Ambas son automáticas y se reevalúan en cada pasada.
  - `reclasificar_todo` calcula todo en memoria dentro de una transacción y escribe solo lo que cambia (idempotente). Sustituye a `reclasificar_traspasos`. Se ejecuta tras cada importación y con `POST /reclasificar`.
- **Alternativas descartadas:**
  - *Quitar tildes en `normalizar_concepto`:* rompería la deduplicación de todo lo ya importado.
  - *Marcar `Incoming/Outgoing transfer` como traspaso por texto:* ocultaría pagos reales a terceros.
  - *Columna de origen (`auto`/`regla`/`manual`) también para categorías:* más migración y UI; basta con tratar `Nómina` y `Recibos` como automáticas.
- **Consecuencias:** Menos trabajo manual y datos antiguos reclasificables sin reimportar. Deuda: lo reclasificado a mano **antes** de la migración v5 no está marcado como manual y puede recalcularse; la clasificación por texto usa subcadenas (un patrón demasiado corto puede casar de más); sigue sin haber IA ni vista de "pendientes de revisar".

---

## 0015 - Mes imputado: mover un movimiento de mes sin tocar su fecha bancaria
- **Fecha:** 2026-12-18
- **Estado:** Propuesta
- **Contexto:** Todo se agrupaba por la fecha en que entra el dinero. Una nómina de noviembre cobrada el 1 de diciembre dejaba noviembre sin ingresos y diciembre con dos, y descuadraba la gráfica, la tasa de ahorro y la capacidad mensual.
- **Decisión:**
  - Columna `mes_imputado` (`AAAA-MM`, `NULL` = mes natural), migración v7, editable con `PATCH /movimientos/{id}/mes` y un selector de mes en Movimientos.
  - La fecha bancaria no cambia, así que la huella de deduplicación sigue igual y reimportar no duplica ni pierde la imputación.
  - A efectos de cálculo y filtros el movimiento cuenta con la **fecha efectiva**: el último día del mes imputado. Se calcula en SQL (`FECHA_EFECTIVA`) y la usan por igual los filtros de periodo y los datos que reciben los cálculos, de modo que `nucleo` no necesita saber nada de imputaciones.
  - Imputar al mismo mes del banco equivale a quitar la imputación.
  - Emparejar traspasos y detectar series mensuales al reclasificar usan la fecha bancaria.
- **Alternativas descartadas:**
  - *Mismo día del mes imputado (1 dic → 1 nov):* la nómina quedaba a 1 día de la del 31 de octubre y se rompía la detección de series mensuales (25-35 días). El último día del mes la deja a ~30.
  - *Campo nuevo en `Movimiento`:* obligaba a tocar los ~30 constructores y todos los cálculos.
  - *Imputación automática de nóminas cobradas los primeros días del mes:* es una suposición que puede fallar; se prefiere no clasificar a clasificar mal y sugerirla más adelante.
- **Consecuencias:** El mes a mes refleja a qué mes pertenece cada ingreso o gasto. Límite: los cálculos de `/resumen` y `/recurrentes` ven la fecha efectiva, por lo que mezclar movimientos movidos y no movidos de una misma serie puede alterar los intervalos entre cobros. Hay que imputar la serie con criterio coherente.

