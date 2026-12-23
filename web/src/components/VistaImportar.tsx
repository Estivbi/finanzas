import { useRef, useState } from "react";
import {
  Banco,
  MapeoCsvGenerico,
  RespuestaImportar,
  importarArchivo,
} from "../api";
import { IconoArchivo } from "./Iconos";

interface Props {
  onImportado: () => Promise<void>;
}

const BANCOS: { id: Banco; nombre: string; formatos: string }[] = [
  { id: "revolut", nombre: "Revolut", formatos: "Extracto .csv (ES / EN)" },
  { id: "bbva", nombre: "BBVA", formatos: "Excel .xlsx o .csv" },
  {
    id: "trade_republic",
    nombre: "Trade Republic",
    formatos: "Extracto .pdf o .csv",
  },
  {
    id: "otro",
    nombre: "Otro banco (CSV)",
    formatos: "Cualquier banco · mapeo de columnas",
  },
];

const CLAVE_PERFILES = "finanzas_perfiles_csv";

function cargarPerfiles(): Record<string, MapeoCsvGenerico> {
  try {
    const raw = window.localStorage.getItem(CLAVE_PERFILES);
    if (!raw) return {};
    return JSON.parse(raw) as Record<string, MapeoCsvGenerico>;
  } catch {
    return {};
  }
}

function guardarPerfiles(perfiles: Record<string, MapeoCsvGenerico>) {
  try {
    window.localStorage.setItem(CLAVE_PERFILES, JSON.stringify(perfiles));
  } catch {
    // Ignora si el navegador restringe localStorage
  }
}

/** Extrae las cabeceras de la primera línea no vacía de un CSV local (soporta `,`, `;` y `\t`). */
function extraerCabecerasCsv(texto: string): string[] {
  const limpio = texto.replace(/^\uFEFF/, "");
  const linea = limpio.split(/\r?\n/).find((l) => l.trim().length > 0) ?? "";
  if (!linea) return [];

  const nPc = (linea.match(/;/g) ?? []).length;
  const nComa = (linea.match(/,/g) ?? []).length;
  const nTab = (linea.match(/\t/g) ?? []).length;
  const delim =
    nTab > nPc && nTab > nComa ? "\t" : nPc >= nComa && nPc > 0 ? ";" : ",";

  const cols: string[] = [];
  let actual = "";
  let enComillas = false;

  for (let i = 0; i < linea.length; i++) {
    const ch = linea[i];
    if (ch === '"') {
      enComillas = !enComillas;
    } else if (ch === delim && !enComillas) {
      cols.push(actual.trim());
      actual = "";
    } else {
      actual += ch;
    }
  }
  cols.push(actual.trim());
  return cols.filter((c) => c.length > 0);
}

function adivinarColumna(cabeceras: string[], pistas: string[]): string {
  for (const pista of pistas) {
    const hit = cabeceras.find((c) => c.toLowerCase().includes(pista));
    if (hit) return hit;
  }
  return "";
}

export function VistaImportar({ onImportado }: Props) {
  const [banco, setBanco] = useState<Banco>("revolut");
  const [archivo, setArchivo] = useState<File | null>(null);
  const [cabeceras, setCabeceras] = useState<string[]>([]);
  const [cuenta, setCuenta] = useState("");
  const [colFecha, setColFecha] = useState("");
  const [colConcepto, setColConcepto] = useState("");
  const [colImporte, setColImporte] = useState("");
  const [colDivisa, setColDivisa] = useState("");
  const [divisaDefecto, setDivisaDefecto] = useState("EUR");
  const [perfiles, setPerfiles] = useState<Record<string, MapeoCsvGenerico>>(
    cargarPerfiles
  );
  const [arrastrando, setArrastrando] = useState(false);
  const [cargando, setCargando] = useState(false);
  const [resultado, setResultado] = useState<RespuestaImportar | null>(null);
  const [error, setError] = useState<string | null>(null);
  const inputRef = useRef<HTMLInputElement | null>(null);

  async function analizarCabeceras(f: File) {
    try {
      const trozo = await f.slice(0, 8192).text();
      const cols = extraerCabecerasCsv(trozo);
      setCabeceras(cols);
      if (cols.length > 0) {
        setColFecha(adivinarColumna(cols, ["fecha", "date", "f. valor", "valor"]) || cols[0]);
        setColConcepto(
          adivinarColumna(cols, ["concepto", "descrip", "description", "detalle", "movimiento"]) ||
            cols[1] ||
            cols[0]
        );
        setColImporte(
          adivinarColumna(cols, ["importe", "amount", "cantidad", "cuantía", "valor"]) ||
            cols[2] ||
            cols[0]
        );
        setColDivisa(adivinarColumna(cols, ["divisa", "moneda", "currency"]));
      }
    } catch {
      setCabeceras([]);
    }
  }

  function seleccionarArchivo(f: File | null) {
    setArchivo(f);
    setError(null);
    setCabeceras([]);
    if (!f) return;
    const nombre = f.name.toLowerCase();
    if (nombre.endsWith(".xlsx")) {
      setBanco("bbva");
    } else if (nombre.endsWith(".pdf")) {
      setBanco("trade_republic");
    } else if (nombre.endsWith(".csv")) {
      void analizarCabeceras(f);
    }
  }

  function aplicarPerfil(nombrePerfil: string) {
    const p = perfiles[nombrePerfil];
    if (!p) return;
    setCuenta(p.cuenta);
    setColFecha(p.col_fecha);
    setColConcepto(p.col_concepto);
    setColImporte(p.col_importe);
    setColDivisa(p.col_divisa ?? "");
    setDivisaDefecto(p.divisa ?? "EUR");
  }

  function guardarPerfilActual() {
    const nombre = cuenta.trim();
    if (!nombre || !colFecha || !colConcepto || !colImporte) {
      setError("Indica nombre del banco y las 3 columnas obligatorias para guardar el perfil.");
      return;
    }
    const nuevos: Record<string, MapeoCsvGenerico> = {
      ...perfiles,
      [nombre]: {
        cuenta: nombre,
        col_fecha: colFecha,
        col_concepto: colConcepto,
        col_importe: colImporte,
        col_divisa: colDivisa || undefined,
        divisa: divisaDefecto || "EUR",
      },
    };
    setPerfiles(nuevos);
    guardarPerfiles(nuevos);
    setError(null);
  }

  function manejarDrop(e: React.DragEvent<HTMLDivElement>) {
    e.preventDefault();
    setArrastrando(false);
    const f = e.dataTransfer.files?.[0] ?? null;
    seleccionarArchivo(f);
  }

  async function enviar(e: React.FormEvent) {
    e.preventDefault();
    if (!archivo) {
      setError("Arrastra o selecciona primero un archivo (.csv, .xlsx o .pdf).");
      return;
    }

    if (banco === "otro" && (!colFecha || !colConcepto || !colImporte)) {
      setError("Selecciona las columnas de Fecha, Concepto e Importe para el CSV genérico.");
      return;
    }

    setCargando(true);
    setError(null);
    setResultado(null);

    try {
      const bytes = await archivo.arrayBuffer();
      const res = await importarArchivo(
        banco,
        bytes,
        banco === "otro"
          ? {
              cuenta: cuenta.trim() || "Otro banco",
              col_fecha: colFecha,
              col_concepto: colConcepto,
              col_importe: colImporte,
              col_divisa: colDivisa || undefined,
              divisa: divisaDefecto || "EUR",
            }
          : undefined
      );
      setResultado(res);
      await onImportado();
    } catch (err) {
      setError(err instanceof Error ? err.message : "Error al importar");
    } finally {
      setCargando(false);
    }
  }

  const nombresPerfiles = Object.keys(perfiles);

  return (
    <section className="card">
      <h2>Importar extracto bancario</h2>
      <p className="vacio" style={{ marginBottom: "1rem" }}>
        Todo se procesa localmente en <code>127.0.0.1</code> sin salir de tu
        equipo. Volver a importar el mismo archivo nunca crea duplicados.
      </p>

      <form onSubmit={enviar}>
        <div
          className="banco-selector"
          role="radiogroup"
          aria-label="Selecciona tu banco"
        >
          {BANCOS.map((b) => (
            <button
              key={b.id}
              type="button"
              role="radio"
              aria-checked={banco === b.id}
              className={`banco-opcion ${banco === b.id ? "activo" : ""}`}
              onClick={() => {
                setBanco(b.id);
                if (b.id === "otro" && archivo && cabeceras.length === 0) {
                  void analizarCabeceras(archivo);
                }
              }}
            >
              <strong>{b.nombre}</strong>
              <span>{b.formatos}</span>
            </button>
          ))}
        </div>

        <div
          className={`dropzone ${arrastrando ? "activa" : ""}`}
          role="button"
          tabIndex={0}
          aria-label="Seleccionar o arrastrar extracto bancario"
          onClick={() => inputRef.current?.click()}
          onKeyDown={(e) => {
            if (e.key === "Enter" || e.key === " ") {
              e.preventDefault();
              inputRef.current?.click();
            }
          }}
          onDragOver={(e) => {
            e.preventDefault();
            setArrastrando(true);
          }}
          onDragLeave={() => setArrastrando(false)}
          onDrop={manejarDrop}
        >
          <input
            ref={inputRef}
            type="file"
            style={{ display: "none" }}
            accept=".csv,.xlsx,.pdf,text/csv,application/pdf,application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
            onChange={(e) => seleccionarArchivo(e.target.files?.[0] ?? null)}
          />
          <div className="dropzone-icono">
            <IconoArchivo size={26} />
          </div>
          <p className="dropzone-titulo">
            {arrastrando
              ? "Suelta el archivo aquí"
              : "Arrastra tu extracto aquí o haz clic para buscar"}
          </p>
          <p className="subtitulo">
            Admite <code>.csv</code> (cualquier banco), <code>.xlsx</code> (BBVA) y{" "}
            <code>.pdf</code> (Trade Republic) · Máx. 10 MiB
          </p>
          {archivo && (
            <span className="dropzone-archivo">
              {archivo.name} ({Math.max(1, Math.round(archivo.size / 1024))} KB)
            </span>
          )}
        </div>

        {banco === "otro" && (
          <div
            className="card"
            style={{
              background: "var(--bg-subtle)",
              marginBottom: "1rem",
              boxShadow: "none",
            }}
          >
            <div
              style={{
                display: "flex",
                justifyContent: "space-between",
                alignItems: "center",
                gap: "0.75rem",
                flexWrap: "wrap",
                marginBottom: "0.75rem",
              }}
            >
              <h3 style={{ margin: 0 }}>Mapeo de columnas CSV</h3>
              {nombresPerfiles.length > 0 && (
                <div style={{ display: "flex", gap: "0.4rem", flexWrap: "wrap" }}>
                  {nombresPerfiles.map((np) => (
                    <button
                      key={np}
                      type="button"
                      className="btn-sec"
                      onClick={() => aplicarPerfil(np)}
                    >
                      Usar perfil: {np}
                    </button>
                  ))}
                </div>
              )}
            </div>

            <div className="fila-form" style={{ marginBottom: "0.5rem" }}>
              <label className="campo">
                Nombre del banco / cuenta
                <input
                  type="text"
                  placeholder="Ej. ING, CaixaBank, Santander"
                  value={cuenta}
                  onChange={(e) => setCuenta(e.target.value)}
                />
              </label>

              <label className="campo">
                Columna Fecha *
                {cabeceras.length > 0 ? (
                  <select
                    value={colFecha}
                    onChange={(e) => setColFecha(e.target.value)}
                  >
                    <option value="">Selecciona...</option>
                    {cabeceras.map((c) => (
                      <option key={`f-${c}`} value={c}>
                        {c}
                      </option>
                    ))}
                  </select>
                ) : (
                  <input
                    type="text"
                    placeholder="Fecha"
                    value={colFecha}
                    onChange={(e) => setColFecha(e.target.value)}
                  />
                )}
              </label>

              <label className="campo">
                Columna Concepto *
                {cabeceras.length > 0 ? (
                  <select
                    value={colConcepto}
                    onChange={(e) => setColConcepto(e.target.value)}
                  >
                    <option value="">Selecciona...</option>
                    {cabeceras.map((c) => (
                      <option key={`c-${c}`} value={c}>
                        {c}
                      </option>
                    ))}
                  </select>
                ) : (
                  <input
                    type="text"
                    placeholder="Descripción"
                    value={colConcepto}
                    onChange={(e) => setColConcepto(e.target.value)}
                  />
                )}
              </label>

              <label className="campo">
                Columna Importe *
                {cabeceras.length > 0 ? (
                  <select
                    value={colImporte}
                    onChange={(e) => setColImporte(e.target.value)}
                  >
                    <option value="">Selecciona...</option>
                    {cabeceras.map((c) => (
                      <option key={`i-${c}`} value={c}>
                        {c}
                      </option>
                    ))}
                  </select>
                ) : (
                  <input
                    type="text"
                    placeholder="Importe"
                    value={colImporte}
                    onChange={(e) => setColImporte(e.target.value)}
                  />
                )}
              </label>

              <label className="campo">
                Columna Divisa (opcional)
                {cabeceras.length > 0 ? (
                  <select
                    value={colDivisa}
                    onChange={(e) => setColDivisa(e.target.value)}
                  >
                    <option value="">Usar divisa por defecto</option>
                    {cabeceras.map((c) => (
                      <option key={`d-${c}`} value={c}>
                        {c}
                      </option>
                    ))}
                  </select>
                ) : (
                  <input
                    type="text"
                    placeholder="Divisa"
                    value={colDivisa}
                    onChange={(e) => setColDivisa(e.target.value)}
                  />
                )}
              </label>

              <label className="campo" style={{ maxWidth: 110 }}>
                Divisa defecto
                <input
                  type="text"
                  value={divisaDefecto}
                  onChange={(e) => setDivisaDefecto(e.target.value)}
                />
              </label>

              <button
                type="button"
                className="btn-sec"
                onClick={guardarPerfilActual}
              >
                Guardar perfil
              </button>
            </div>
          </div>
        )}

        <div className="fila-form" style={{ justifyContent: "flex-end" }}>
          {archivo && (
            <button
              type="button"
              className="btn-sec"
              onClick={() => {
                setArchivo(null);
                setCabeceras([]);
                setResultado(null);
                setError(null);
              }}
            >
              Limpiar
            </button>
          )}
          <button
            className="btn"
            type="submit"
            disabled={cargando || !archivo}
          >
            {cargando ? "Importando..." : "Importar extracto"}
          </button>
        </div>
      </form>

      {error && <div className="alerta error">{error}</div>}

      {resultado && (
        <>
          <div
            className={`alerta ${
              resultado.errores.length === 0
                ? "ok"
                : resultado.importados === 0
                  ? "error"
                  : "warn"
            }`}
          >
            <strong>
              {resultado.errores.length === 0
                ? "Importación completada:"
                : resultado.importados === 0
                  ? "Error al importar:"
                  : "Importación parcial con errores:"}
            </strong>{" "}
            {resultado.importados} nuevos, {resultado.duplicados} duplicados,{" "}
            {resultado.omitidos} omitidos, {resultado.errores.length} errores.
          </div>

          {resultado.errores.length > 0 && (
            <div className="tabla-wrap">
              <table>
                <thead>
                  <tr>
                    <th>Fila</th>
                    <th>Columna</th>
                    <th>Motivo</th>
                  </tr>
                </thead>
                <tbody>
                  {resultado.errores.map((err, i) => (
                    <tr key={`${err.fila}-${err.columna}-${i}`}>
                      <td>{err.fila}</td>
                      <td>{err.columna}</td>
                      <td>{err.motivo}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </>
      )}
    </section>
  );
}
