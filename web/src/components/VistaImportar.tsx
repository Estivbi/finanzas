import { useState } from "react";
import { Banco, RespuestaImportar, importarArchivo } from "../api";

interface Props {
  onImportado: () => Promise<void>;
}

export function VistaImportar({ onImportado }: Props) {
  const [banco, setBanco] = useState<Banco>("revolut");
  const [archivo, setArchivo] = useState<File | null>(null);
  const [cargando, setCargando] = useState(false);
  const [resultado, setResultado] = useState<RespuestaImportar | null>(null);
  const [error, setError] = useState<string | null>(null);

  async function enviar(e: React.FormEvent) {
    e.preventDefault();
    if (!archivo) {
      setError("Selecciona primero un archivo (.csv, .xlsx o .pdf).");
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
      <p className="vacio">
        Admite CSV (Revolut, BBVA, Trade Republic), Excel <code>.xlsx</code>{" "}
        (BBVA) y extractos <code>.pdf</code> (Trade Republic). Todo se procesa
        en tu Mac (127.0.0.1) y volver a importar el mismo archivo no crea
        duplicados.
      </p>

      <form className="fila-form" onSubmit={enviar}>
        <label className="campo">
          Banco
          <select
            value={banco}
            onChange={(e) => setBanco(e.target.value as Banco)}
          >
            <option value="revolut">Revolut (.csv)</option>
            <option value="bbva">BBVA (.csv / .xlsx)</option>
            <option value="trade_republic">Trade Republic (.pdf / .csv)</option>
          </select>
        </label>

        <label className="campo">
          Archivo
          <input
            type="file"
            accept=".csv,.xlsx,.pdf,text/csv,application/pdf,application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
            onChange={(e) => setArchivo(e.target.files?.[0] ?? null)}
          />
        </label>

        <button className="btn" type="submit" disabled={cargando}>
          {cargando ? "Importando..." : "Importar"}
        </button>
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
