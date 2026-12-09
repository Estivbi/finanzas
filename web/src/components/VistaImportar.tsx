import { useRef, useState } from "react";
import { Banco, RespuestaImportar, importarArchivo } from "../api";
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
];

export function VistaImportar({ onImportado }: Props) {
  const [banco, setBanco] = useState<Banco>("revolut");
  const [archivo, setArchivo] = useState<File | null>(null);
  const [arrastrando, setArrastrando] = useState(false);
  const [cargando, setCargando] = useState(false);
  const [resultado, setResultado] = useState<RespuestaImportar | null>(null);
  const [error, setError] = useState<string | null>(null);
  const inputRef = useRef<HTMLInputElement | null>(null);

  function seleccionarArchivo(f: File | null) {
    setArchivo(f);
    setError(null);
    if (!f) return;
    const nombre = f.name.toLowerCase();
    if (nombre.endsWith(".xlsx")) {
      setBanco("bbva");
    } else if (nombre.endsWith(".pdf")) {
      setBanco("trade_republic");
    }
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

    setCargando(true);
    setError(null);
    setResultado(null);

    try {
      const bytes = await archivo.arrayBuffer();
      const res = await importarArchivo(banco, bytes);
      setResultado(res);
      await onImportado();
    } catch (err) {
      setError(err instanceof Error ? err.message : "Error al importar");
    } finally {
      setCargando(false);
    }
  }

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
              onClick={() => setBanco(b.id)}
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
            Admite <code>.csv</code>, <code>.xlsx</code> (BBVA) y{" "}
            <code>.pdf</code> (Trade Republic) · Máx. 10 MiB
          </p>
          {archivo && (
            <span className="dropzone-archivo">
              {archivo.name} ({Math.max(1, Math.round(archivo.size / 1024))} KB)
            </span>
          )}
        </div>

        <div className="fila-form" style={{ justifyContent: "flex-end" }}>
          {archivo && (
            <button
              type="button"
              className="btn-sec"
              onClick={() => {
                setArchivo(null);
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
