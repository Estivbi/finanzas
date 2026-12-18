import { useState } from "react";
import { Regla, guardarRegla } from "../api";
import { PanelClasificacion } from "./PanelClasificacion";

interface Props {
  reglas: Regla[];
  onCambio: () => Promise<void>;
}

export function VistaReglas({ reglas, onCambio }: Props) {
  const [patron, setPatron] = useState("");
  const [categoria, setCategoria] = useState("");
  const [prioridad, setPrioridad] = useState("10");
  const [mensaje, setMensaje] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  async function enviar(e: React.FormEvent) {
    e.preventDefault();
    setError(null);
    setMensaje(null);

    if (!patron.trim() || !categoria.trim()) {
      setError("El patrón y la categoría son obligatorios.");
      return;
    }

    try {
      const res = await guardarRegla({
        patron: patron.trim(),
        categoria: categoria.trim(),
        prioridad: Number.parseInt(prioridad, 10) || 10,
      });
      setPatron("");
      setCategoria("");
      setMensaje(
        `Regla guardada. Movimientos sin categoría actualizados: ${res.movimientos_actualizados}.`
      );
      await onCambio();
    } catch (err) {
      setError(err instanceof Error ? err.message : "Error al guardar regla");
    }
  }

  return (
    <>
      <PanelClasificacion onCambio={onCambio} />
      <section className="card">
        <h2>Reglas de categorización</h2>
        <p className="vacio">
          Se evalúan por mayor prioridad y patrón más específico. Las correcciones
          manuales recordadas usan prioridad 100.
        </p>

        <form className="fila-form" onSubmit={enviar}>
          <label className="campo">
            Patrón (subcadena del concepto)
            <input
              type="text"
              placeholder="Ej. gimnasio"
              value={patron}
              onChange={(e) => setPatron(e.target.value)}
            />
          </label>
          <label className="campo">
            Categoría
            <input
              type="text"
              placeholder="Ej. Deporte"
              value={categoria}
              onChange={(e) => setCategoria(e.target.value)}
            />
          </label>
          <label className="campo">
            Prioridad
            <input
              type="number"
              value={prioridad}
              onChange={(e) => setPrioridad(e.target.value)}
              style={{ width: "90px" }}
            />
          </label>
          <button className="btn" type="submit">
            Guardar regla
          </button>
        </form>

        {mensaje && <div className="alerta ok">{mensaje}</div>}
        {error && <div className="alerta error">{error}</div>}

        <div className="tabla-wrap">
          <table>
            <thead>
              <tr>
                <th>Patrón</th>
                <th>Categoría</th>
                <th className="num">Prioridad</th>
              </tr>
            </thead>
            <tbody>
              {reglas.map((r) => (
                <tr key={r.id}>
                  <td>{r.patron}</td>
                  <td>{r.categoria}</td>
                  <td className="num">{r.prioridad}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </section>
    </>
  );
}
