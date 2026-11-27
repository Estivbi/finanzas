import { useState } from "react";
import { Banco, RespuestaImportar, importarCsv } from "../api";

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
      setError("Selecciona primero un archivo CSV.");
      return;
    }

    setCargando(true);
    setError(null);
    setResultado(null);

    try {
      const texto = await archivo.text();
      const res = await importarCsv(banco, texto);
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
      <h2>Importar extracto CSV</h2>
      <p className="vacio">
        Los archivos se procesan exclusivamente en tu Mac (127.0.0.1). Volver a
        importar el mismo CSV no crea duplicados.
      </p>

      <form className="fila-form" onSubmit={enviar}>
        <label className="campo">
          Banco
          <select
            value={banco}
            onChange={(e) => setBanco(e.target.value as Banco)}
          >
            <option value="revolut">Revolut</option>
            <option value="bbva">BBVA</option>
            <option value="trade_republic">Trade Republic</option>
          </select>
        </label>

        <label className="campo">
          Archivo CSV
          <input
            type="file"
            accept=".csv,text/csv"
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
