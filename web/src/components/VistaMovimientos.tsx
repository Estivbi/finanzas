import { useState } from "react";
import {
  ETIQUETA_BANCO,
  ETIQUETA_TIPO,
  Movimiento,
  TipoMovimiento,
  actualizarTipoMovimiento,
  corregirCategoria,
  formatearDinero,
  obtenerMovimientos,
} from "../api";

interface Props {
  movimientos: Movimiento[];
  onCambio: () => Promise<void>;
}

const TIPOS: TipoMovimiento[] = [
  "operativo",
  "traspaso",
  "inversion",
  "extraordinario",
];

export function VistaMovimientos({ movimientos, onCambio }: Props) {
  const [lista, setLista] = useState<Movimiento[]>(movimientos);
  const [banco, setBanco] = useState("");
  const [tipoFiltro, setTipoFiltro] = useState("");
  const [categoria, setCategoria] = useState("");
  const [desde, setDesde] = useState("");
  const [hasta, setHasta] = useState("");
  const [editandoId, setEditandoId] = useState<number | null>(null);
  const [nuevaCat, setNuevaCat] = useState("");
  const [recordar, setRecordar] = useState(true);
  const [mensaje, setMensaje] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  async function aplicarFiltros(e: React.FormEvent) {
    e.preventDefault();
    setError(null);
    try {
      const filtrados = await obtenerMovimientos({
        banco: banco || undefined,
        tipo: tipoFiltro || undefined,
        categoria: categoria.trim() || undefined,
        desde: desde || undefined,
        hasta: hasta || undefined,
      });
      setLista(filtrados);
    } catch (err) {
      setError(err instanceof Error ? err.message : "Error al filtrar");
    }
  }

  async function guardarCorreccion(id: number) {
    if (!nuevaCat.trim()) return;
    setError(null);
    try {
      const actualizado = await corregirCategoria(id, nuevaCat.trim(), recordar);
      setLista((prev) => prev.map((m) => (m.id === id ? actualizado : m)));
      setEditandoId(null);
      setMensaje(
        recordar
          ? "Categoría actualizada y recordada para futuras importaciones."
          : "Categoría actualizada."
      );
      await onCambio();
    } catch (err) {
      setError(err instanceof Error ? err.message : "Error al guardar");
    }
  }

  async function cambiarTipo(id: number, nuevoTipo: TipoMovimiento) {
    setError(null);
    setMensaje(null);
    try {
      const actualizado = await actualizarTipoMovimiento(id, nuevoTipo);
      setLista((prev) => prev.map((m) => (m.id === id ? actualizado : m)));
      setMensaje(
        `Movimiento marcado como "${ETIQUETA_TIPO[nuevoTipo]}". Resumen recalculado.`
      );
      await onCambio();
    } catch (err) {
      setError(err instanceof Error ? err.message : "Error al cambiar tipo");
    }
  }

  return (
    <section className="card">
      <h2>Movimientos</h2>
      <p className="vacio">
        Marca préstamos o compras puntuales como <strong>Extraordinario</strong>{" "}
        y movimientos entre tus cuentas como <strong>Traspaso</strong> para que
        no distorsionen tu resumen mensual.
      </p>

      <form className="fila-form" onSubmit={aplicarFiltros}>
        <label className="campo">
          Banco
          <select value={banco} onChange={(e) => setBanco(e.target.value)}>
            <option value="">Todos</option>
            <option value="revolut">Revolut</option>
            <option value="bbva">BBVA</option>
            <option value="trade_republic">Trade Republic</option>
          </select>
        </label>
        <label className="campo">
          Tipo
          <select
            value={tipoFiltro}
            onChange={(e) => setTipoFiltro(e.target.value)}
          >
            <option value="">Todos</option>
            {TIPOS.map((t) => (
              <option key={t} value={t}>
                {ETIQUETA_TIPO[t]}
              </option>
            ))}
          </select>
        </label>
        <label className="campo">
          Categoría
          <input
            type="text"
            placeholder="Ej. Restauración"
            value={categoria}
            onChange={(e) => setCategoria(e.target.value)}
          />
        </label>
        <label className="campo">
          Desde
          <input
            type="date"
            value={desde}
            onChange={(e) => setDesde(e.target.value)}
          />
        </label>
        <label className="campo">
          Hasta
          <input
            type="date"
            value={hasta}
            onChange={(e) => setHasta(e.target.value)}
          />
        </label>
        <button className="btn" type="submit">
          Filtrar
        </button>
      </form>

      {mensaje && <div className="alerta ok">{mensaje}</div>}
      {error && <div className="alerta error">{error}</div>}

      {lista.length === 0 ? (
        <p className="vacio">No hay movimientos que coincidan con el filtro.</p>
      ) : (
        <div className="tabla-wrap">
          <table>
            <thead>
              <tr>
                <th>Fecha</th>
                <th>Banco</th>
                <th>Concepto</th>
                <th>Tipo</th>
                <th>Categoría</th>
                <th className="num">Importe</th>
              </tr>
            </thead>
            <tbody>
              {lista.map((m) => (
                <tr key={m.id}>
                  <td>{m.fecha}</td>
                  <td>{ETIQUETA_BANCO[m.banco]}</td>
                  <td>{m.concepto}</td>
                  <td>
                    <select
                      aria-label={`Tipo de movimiento ${m.id}`}
                      value={m.tipo}
                      onChange={(e) =>
                        void cambiarTipo(m.id, e.target.value as TipoMovimiento)
                      }
                    >
                      {TIPOS.map((t) => (
                        <option key={t} value={t}>
                          {ETIQUETA_TIPO[t]}
                        </option>
                      ))}
                    </select>
                  </td>
                  <td>
                    {editandoId === m.id ? (
                      <div className="fila-form" style={{ marginBottom: 0 }}>
                        <input
                          type="text"
                          aria-label="Nueva categoría"
                          value={nuevaCat}
                          onChange={(e) => setNuevaCat(e.target.value)}
                        />
                        <label style={{ fontSize: "0.8rem" }}>
                          <input
                            type="checkbox"
                            checked={recordar}
                            onChange={(e) => setRecordar(e.target.checked)}
                          />{" "}
                          Recordar
                        </label>
                        <button
                          type="button"
                          className="btn"
                          onClick={() => guardarCorreccion(m.id)}
                        >
                          Guardar
                        </button>
                        <button
                          type="button"
                          className="btn-sec"
                          onClick={() => setEditandoId(null)}
                        >
                          Cancelar
                        </button>
                      </div>
                    ) : (
                      <span>
                        {m.categoria ?? "Sin categoría"}{" "}
                        <button
                          type="button"
                          className="btn-sec"
                          onClick={() => {
                            setEditandoId(m.id);
                            setNuevaCat(m.categoria ?? "");
                            setRecordar(true);
                            setMensaje(null);
                          }}
                        >
                          Editar
                        </button>
                      </span>
                    )}
                  </td>
                  <td
                    className={`num ${m.importe >= 0 ? "positivo" : "negativo"}`}
                  >
                    {formatearDinero(m.importe, m.divisa)}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </section>
  );
}
