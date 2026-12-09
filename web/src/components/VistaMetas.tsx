import { useState } from "react";
import {
  EstadoMeta,
  MetaConProyeccion,
  formatearDinero,
  guardarMeta,
  parsearEurosACentimos,
} from "../api";

interface Props {
  metas: MetaConProyeccion[];
  onCambio: () => Promise<void>;
}

const ETIQUETA_ESTADO: Record<EstadoMeta, string> = {
  completada: "Completada",
  en_camino: "En camino",
  justo: "Justo",
  atrasada: "Atrasada",
};

export function VistaMetas({ metas, onCambio }: Props) {
  const [nombre, setNombre] = useState("Coche");
  const [objetivoTxt, setObjetivoTxt] = useState("12000");
  const [ahorradoTxt, setAhorradoTxt] = useState("2000");
  const [fechaObjetivo, setFechaObjetivo] = useState("2028-06-01");
  const [error, setError] = useState<string | null>(null);
  const [mensaje, setMensaje] = useState<string | null>(null);

  async function enviar(e: React.FormEvent) {
    e.preventDefault();
    setError(null);
    setMensaje(null);

    const objetivo = parsearEurosACentimos(objetivoTxt);
    const ahorrado = parsearEurosACentimos(ahorradoTxt);

    if (!nombre.trim()) {
      setError("Indica un nombre para la meta.");
      return;
    }
    if (objetivo === null || objetivo <= 0) {
      setError("El importe objetivo debe ser un número positivo (ej. 12000).");
      return;
    }
    if (ahorrado === null || ahorrado < 0) {
      setError("El importe ahorrado debe ser cero o positivo.");
      return;
    }
    if (!fechaObjetivo) {
      setError("Indica una fecha objetivo.");
      return;
    }

    try {
      await guardarMeta({
        nombre: nombre.trim(),
        objetivo,
        ahorrado,
        divisa: "EUR",
        fecha_objetivo: fechaObjetivo,
      });
      setMensaje("Meta guardada y proyección actualizada.");
      await onCambio();
    } catch (err) {
      setError(err instanceof Error ? err.message : "Error al guardar meta");
    }
  }

  return (
    <>
      <section className="card">
        <h2>Crear o actualizar meta</h2>
        <form className="fila-form" onSubmit={enviar}>
          <label className="campo">
            Nombre
            <input
              type="text"
              value={nombre}
              onChange={(e) => setNombre(e.target.value)}
            />
          </label>
          <label className="campo">
            Objetivo (€)
            <input
              type="text"
              inputMode="decimal"
              value={objetivoTxt}
              onChange={(e) => setObjetivoTxt(e.target.value)}
            />
          </label>
          <label className="campo">
            Ahorrado (€)
            <input
              type="text"
              inputMode="decimal"
              value={ahorradoTxt}
              onChange={(e) => setAhorradoTxt(e.target.value)}
            />
          </label>
          <label className="campo">
            Fecha objetivo
            <input
              type="date"
              value={fechaObjetivo}
              onChange={(e) => setFechaObjetivo(e.target.value)}
            />
          </label>
          <button className="btn" type="submit">
            Guardar meta
          </button>
        </form>
        {mensaje && <div className="alerta ok">{mensaje}</div>}
        {error && <div className="alerta error">{error}</div>}
      </section>

      {metas.length === 0 ? (
        <section className="card">
          <p className="vacio">Todavía no has definido ninguna meta.</p>
        </section>
      ) : (
        metas.map((m) => {
          const pct = Math.min(
            100,
            Math.round((m.ahorrado / Math.max(1, m.objetivo)) * 100)
          );
          const p = m.proyeccion;
          return (
            <section className="card" key={m.id}>
              <div
                style={{
                  display: "flex",
                  justifyContent: "space-between",
                  alignItems: "center",
                  gap: "0.75rem",
                  marginBottom: "0.65rem",
                  flexWrap: "wrap",
                }}
              >
                <div>
                  <h3 style={{ margin: 0 }}>{m.nombre}</h3>
                  <p className="subtitulo">Fecha objetivo: {m.fecha_objetivo}</p>
                </div>
                <div style={{ display: "flex", alignItems: "center", gap: "0.5rem" }}>
                  <span className="barra-pct" style={{ fontWeight: 700, fontSize: "0.88rem" }}>
                    {pct}%
                  </span>
                  <span className={`badge ${p.estado}`}>
                    {ETIQUETA_ESTADO[p.estado]}
                  </span>
                </div>
              </div>

              <div
                className="barra-fondo grande"
                role="progressbar"
                aria-label={`Progreso de ${m.nombre}: ${pct}%`}
                aria-valuenow={pct}
                aria-valuemin={0}
                aria-valuemax={100}
              >
                <div className="barra-relleno ok" style={{ width: `${pct}%` }} />
              </div>

              <div className="meta-metricas">
                <div>
                  <span className="meta-metrica-lbl">Ahorrado / Objetivo</span>
                  <span className="meta-metrica-val">
                    {formatearDinero(m.ahorrado, m.divisa)} /{" "}
                    {formatearDinero(m.objetivo, m.divisa)}
                  </span>
                </div>
                <div>
                  <span className="meta-metrica-lbl">Aportación necesaria</span>
                  <span className="meta-metrica-val">
                    {formatearDinero(p.aportacion_mensual_necesaria, m.divisa)}/mes
                  </span>
                </div>
                <div>
                  <span className="meta-metrica-lbl">Ahorro medio actual</span>
                  <span
                    className={`meta-metrica-val ${p.ahorro_mensual_estimado >= 0 ? "positivo" : "negativo"}`}
                  >
                    {formatearDinero(p.ahorro_mensual_estimado, m.divisa)}/mes
                  </span>
                </div>
                <div>
                  <span className="meta-metrica-lbl">Proyección actual</span>
                  <span className="meta-metrica-val">
                    {p.meses_estimados_al_ritmo_actual !== null
                      ? `${p.meses_estimados_al_ritmo_actual} meses (${p.fecha_estimada ?? "—"})`
                      : "Sin ritmo suficiente"}
                  </span>
                </div>
              </div>
            </section>
          );
        })
      )}
    </>
  );
}
