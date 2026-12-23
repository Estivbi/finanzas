import { useMemo, useState } from "react";
import {
  ETIQUETA_BANCO,
  ETIQUETA_TIPO,
  Movimiento,
  TipoMovimiento,
  actualizarTipoMovimiento,
  imputarMesMovimiento,
  corregirCategoria,
  formatearDinero,
  obtenerMovimientos,
} from "../api";

interface Props {
  movimientos: Movimiento[];
  onCambio: () => Promise<void>;
}

type Orden = "fecha_desc" | "importe_abs_desc" | "importe_asc";

const TIPOS: TipoMovimiento[] = [
  "operativo",
  "traspaso",
  "inversion",
  "extraordinario",
];

const TAMANOS_PAGINA = [25, 50, 100];

export function VistaMovimientos({ movimientos, onCambio }: Props) {
  const [lista, setLista] = useState<Movimiento[]>(movimientos);
  const [banco, setBanco] = useState("");
  const [tipoFiltro, setTipoFiltro] = useState("");
  const [categoria, setCategoria] = useState("");
  const [desde, setDesde] = useState("");
  const [hasta, setHasta] = useState("");
  const [orden, setOrden] = useState<Orden>("fecha_desc");
  const [porPagina, setPorPagina] = useState(25);
  const [pagina, setPagina] = useState(1);
  const [editandoId, setEditandoId] = useState<number | null>(null);
  const [nuevaCat, setNuevaCat] = useState("");
  const [recordar, setRecordar] = useState(true);
  const [mensaje, setMensaje] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const listaOrdenada = useMemo(() => {
    const copia = [...lista];
    if (orden === "importe_abs_desc") {
      copia.sort((a, b) => Math.abs(b.importe) - Math.abs(a.importe));
    } else if (orden === "importe_asc") {
      copia.sort((a, b) => a.importe - b.importe);
    }
    return copia;
  }, [lista, orden]);

  const totalPaginas = Math.max(1, Math.ceil(listaOrdenada.length / porPagina));
  const paginaActual = Math.min(pagina, totalPaginas);
  const inicio = (paginaActual - 1) * porPagina;
  const visibles = listaOrdenada.slice(inicio, inicio + porPagina);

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
      setPagina(1);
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

  // `mes` vacío (input de mes borrado) quita la imputación y devuelve el movimiento a su mes.
  async function cambiarMes(id: number, mes: string | null) {
    setError(null);
    setMensaje(null);
    try {
      const actualizado = await imputarMesMovimiento(id, mes);
      setLista((prev) => prev.map((m) => (m.id === id ? actualizado : m)));
      setMensaje(
        actualizado.mes_imputado
          ? `Movimiento contado en ${actualizado.mes_imputado}. La fecha del banco no cambia. Resumen recalculado.`
          : "Movimiento devuelto a su mes. Resumen recalculado."
      );
      await onCambio();
    } catch (err) {
      setError(err instanceof Error ? err.message : "Error al cambiar el mes");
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
            <option value="otro">Otro banco</option>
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
        <label className="campo">
          Orden
          <select
            value={orden}
            onChange={(e) => {
              setOrden(e.target.value as Orden);
              setPagina(1);
            }}
          >
            <option value="fecha_desc">Más recientes</option>
            <option value="importe_abs_desc">Mayor importe</option>
            <option value="importe_asc">Mayor gasto primero</option>
          </select>
        </label>
        <label className="campo">
          Por página
          <select
            value={porPagina}
            onChange={(e) => {
              setPorPagina(Number.parseInt(e.target.value, 10));
              setPagina(1);
            }}
          >
            {TAMANOS_PAGINA.map((n) => (
              <option key={n} value={n}>
                {n}
              </option>
            ))}
          </select>
        </label>
        <button className="btn" type="submit">
          Filtrar
        </button>
      </form>

      {mensaje && <div className="alerta ok">{mensaje}</div>}
      {error && <div className="alerta error">{error}</div>}

      {listaOrdenada.length === 0 ? (
        <p className="vacio">No hay movimientos que coincidan con el filtro.</p>
      ) : (
        <>
          <div
            className="fila-form"
            style={{ justifyContent: "space-between", marginBottom: "0.6rem" }}
          >
            <span className="subtitulo">
              Mostrando {inicio + 1}–
              {Math.min(inicio + porPagina, listaOrdenada.length)} de{" "}
              {listaOrdenada.length} · Página {paginaActual} de {totalPaginas}
            </span>
            <div style={{ display: "flex", gap: "0.4rem" }}>
              <button
                type="button"
                className="btn-sec"
                disabled={paginaActual <= 1}
                onClick={() => setPagina((p) => Math.max(1, p - 1))}
              >
                Anterior
              </button>
              <button
                type="button"
                className="btn-sec"
                disabled={paginaActual >= totalPaginas}
                onClick={() => setPagina((p) => Math.min(totalPaginas, p + 1))}
              >
                Siguiente
              </button>
            </div>
          </div>

          <div className="tabla-wrap">
            <table>
              <thead>
                <tr>
                  <th>Fecha banco</th>
                  <th>Cuenta en</th>
                  <th>Banco</th>
                  <th>Concepto</th>
                  <th>Tipo</th>
                  <th>Categoría</th>
                  <th className="num">Importe</th>
                </tr>
              </thead>
              <tbody>
                {visibles.map((m) => (
                  <tr key={m.id}>
                    <td>{m.fecha_banco}</td>
                    <td>
                      <input
                        type="month"
                        aria-label={`Mes al que cuenta el movimiento ${m.id}`}
                        title="Mes en el que este movimiento cuenta para el resumen y la gráfica"
                        value={m.mes_imputado ?? m.fecha_banco.slice(0, 7)}
                        onChange={(e) =>
                          void cambiarMes(m.id, e.target.value || null)
                        }
                      />
                      {m.mes_imputado && (
                        <span className="subtitulo"> movido</span>
                      )}
                    </td>
                    <td>{ETIQUETA_BANCO[m.banco]}</td>
                    <td>{m.concepto}</td>
                    <td>
                      <select
                        aria-label={`Tipo de movimiento ${m.id}`}
                        value={m.tipo}
                        onChange={(e) =>
                          void cambiarTipo(
                            m.id,
                            e.target.value as TipoMovimiento
                          )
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

          {totalPaginas > 1 && (
            <div
              className="fila-form"
              style={{
                justifyContent: "flex-end",
                marginTop: "0.75rem",
                marginBottom: 0,
              }}
            >
              <button
                type="button"
                className="btn-sec"
                disabled={paginaActual <= 1}
                onClick={() => setPagina((p) => Math.max(1, p - 1))}
              >
                Anterior
              </button>
              <button
                type="button"
                className="btn-sec"
                disabled={paginaActual >= totalPaginas}
                onClick={() => setPagina((p) => Math.min(totalPaginas, p + 1))}
              >
                Siguiente
              </button>
            </div>
          )}
        </>
      )}
    </section>
  );
}
