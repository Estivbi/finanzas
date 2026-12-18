import { useCallback, useEffect, useState } from "react";
import {
  ETIQUETA_TIPO,
  PatronTipo,
  TipoMovimiento,
  borrarPatronTipo,
  guardarPatronTipo,
  listarPatronesTipo,
  reclasificarTodo,
} from "../api";

interface Props {
  /** Recarga movimientos, resumen y reglas tras reclasificar. */
  onCambio: () => Promise<void>;
}

const TIPOS: TipoMovimiento[] = [
  "traspaso",
  "inversion",
  "extraordinario",
  "operativo",
];

// Panel de clasificación automática: patrones de tipo editables y el botón que
// aplica todas las reglas a lo ya importado. Vive aparte de las reglas de
// categoría porque decide algo distinto (si cuenta o no como ingreso/gasto real).
export function PanelClasificacion({ onCambio }: Props) {
  const [patrones, setPatrones] = useState<PatronTipo[]>([]);
  const [patron, setPatron] = useState("");
  const [tipo, setTipo] = useState<TipoMovimiento>("traspaso");
  const [mensaje, setMensaje] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [ocupado, setOcupado] = useState(false);

  const cargar = useCallback(async () => {
    try {
      setPatrones(await listarPatronesTipo());
    } catch (err) {
      setError(
        err instanceof Error ? err.message : "Error al cargar los patrones"
      );
    }
  }, []);

  useEffect(() => {
    void cargar();
  }, [cargar]);

  async function anadir(e: React.FormEvent) {
    e.preventDefault();
    setError(null);
    setMensaje(null);
    if (!patron.trim()) {
      setError("El patrón es obligatorio.");
      return;
    }
    try {
      await guardarPatronTipo({ patron: patron.trim(), tipo });
      setPatron("");
      setMensaje(
        "Patrón guardado. Pulsa «Reclasificar todo» para aplicarlo a lo ya importado."
      );
      await cargar();
    } catch (err) {
      setError(err instanceof Error ? err.message : "Error al guardar");
    }
  }

  async function borrar(id: number) {
    setError(null);
    setMensaje(null);
    try {
      await borrarPatronTipo(id);
      await cargar();
    } catch (err) {
      setError(err instanceof Error ? err.message : "Error al borrar");
    }
  }

  async function reclasificar() {
    setError(null);
    setMensaje(null);
    setOcupado(true);
    try {
      const r = await reclasificarTodo();
      setMensaje(
        `Reclasificado: ${r.tipos} cambios de tipo, ${r.categorias_regla} categorías por regla y ${r.categorias_recurrentes} por recurrencia (nómina y recibos). Lo que fijaste a mano no se ha tocado.`
      );
      await onCambio();
    } catch (err) {
      setError(err instanceof Error ? err.message : "Error al reclasificar");
    } finally {
      setOcupado(false);
    }
  }

  return (
    <section className="card">
      <div
        className="fila-form"
        style={{ marginBottom: 0, justifyContent: "space-between" }}
      >
        <div>
          <h2 style={{ marginBottom: "0.2rem" }}>Clasificación automática</h2>
          <p className="vacio" style={{ margin: 0 }}>
            Al importar se detectan solos los traspasos entre tus cuentas, los
            préstamos, la nómina y los recibos mensuales. Aquí defines qué
            textos fijan el tipo de un movimiento. Una cuota de préstamo que
            pagas cuenta como gasto; el dinero que recibes del préstamo, no.
          </p>
        </div>
        <button
          type="button"
          className="btn"
          onClick={() => void reclasificar()}
          disabled={ocupado}
        >
          {ocupado ? "Reclasificando…" : "Reclasificar todo"}
        </button>
      </div>

      {mensaje && <div className="alerta ok">{mensaje}</div>}
      {error && <div className="alerta error">{error}</div>}

      <form className="fila-form" onSubmit={anadir}>
        <label className="campo">
          Si el concepto contiene
          <input
            type="text"
            placeholder="Ej. devolucion hacienda"
            value={patron}
            onChange={(e) => setPatron(e.target.value)}
          />
        </label>
        <label className="campo">
          Tipo
          <select
            value={tipo}
            onChange={(e) => setTipo(e.target.value as TipoMovimiento)}
          >
            {TIPOS.map((t) => (
              <option key={t} value={t}>
                {ETIQUETA_TIPO[t]}
              </option>
            ))}
          </select>
        </label>
        <button className="btn-sec" type="submit">
          Añadir patrón
        </button>
      </form>

      <div className="tabla-wrap">
        <table>
          <thead>
            <tr>
              <th>Patrón</th>
              <th>Tipo</th>
              <th />
            </tr>
          </thead>
          <tbody>
            {patrones.map((p) => (
              <tr key={p.id}>
                <td>{p.patron}</td>
                <td>{ETIQUETA_TIPO[p.tipo]}</td>
                <td className="num">
                  <button
                    type="button"
                    className="btn-sec"
                    onClick={() => void borrar(p.id)}
                  >
                    Borrar
                  </button>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </section>
  );
}
