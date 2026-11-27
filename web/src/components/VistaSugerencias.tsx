import { Sugerencia, TipoSugerencia, formatearDinero } from "../api";

interface Props {
  sugerencias: Sugerencia[];
}

const ETIQUETA_TIPO: Record<TipoSugerencia, string> = {
  desvio_categoria: "Desvío de gasto",
  recurrentes_anuales: "Gastos recurrentes",
  simulacion_meta: "Simulación de meta",
};

const CLASE_TIPO: Record<TipoSugerencia, string> = {
  desvio_categoria: "atrasada",
  recurrentes_anuales: "justo",
  simulacion_meta: "en_camino",
};

export function VistaSugerencias({ sugerencias }: Props) {
  if (sugerencias.length === 0) {
    return (
      <section className="card">
        <h2>Sugerencias de ahorro</h2>
        <p className="vacio">
          Todavía no hay sugerencias activas. Importa varios meses de movimientos
          o define una meta para ver recomendaciones con su justificación numérica.
        </p>
      </section>
    );
  }

  return (
    <>
      {sugerencias.map((s, idx) => (
        <section className="card" key={`${s.tipo}-${s.titulo}-${idx}`}>
          <div
            style={{
              display: "flex",
              justifyContent: "space-between",
              alignItems: "center",
              gap: "0.75rem",
              marginBottom: "0.5rem",
              flexWrap: "wrap",
            }}
          >
            <h3 style={{ margin: 0 }}>{s.titulo}</h3>
            <span className={`badge ${CLASE_TIPO[s.tipo]}`}>
              {ETIQUETA_TIPO[s.tipo]} ·{" "}
              {formatearDinero(s.impacto_estimado, s.divisa)}
            </span>
          </div>

          <p style={{ margin: "0 0 0.6rem" }}>{s.explicacion}</p>

          <ul
            style={{
              margin: 0,
              paddingLeft: "1.2rem",
              color: "var(--muted)",
              fontSize: "0.86rem",
            }}
          >
            {s.evidencia.map((linea, i) => (
              <li key={i}>{linea}</li>
            ))}
          </ul>
        </section>
      ))}
    </>
  );
}
