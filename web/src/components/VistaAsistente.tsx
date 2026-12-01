import { useState } from "react";
import {
  EstadoAsistente,
  MensajeChat,
  enviarMensajeAsistente,
} from "../api";

interface Props {
  estado: EstadoAsistente | null;
}

const PREGUNTAS_RAPIDAS = [
  "¿Cómo voy este mes y cuánto ahorro realmente?",
  "¿Dónde puedo recortar gastos sin descuidar mis metas?",
  "¿Me puedo permitir una compra de 1.800 €?",
];

export function VistaAsistente({ estado }: Props) {
  const [mensajes, setMensajes] = useState<MensajeChat[]>([]);
  const [entrada, setEntrada] = useState("");
  const [cargando, setCargando] = useState(false);
  const [error, setError] = useState<string | null>(null);

  if (estado === null) {
    return (
      <section className="card">
        <h2>Asistente de control de gastos</h2>
        <p className="vacio">Comprobando estado del asistente...</p>
      </section>
    );
  }

  if (!estado.activo) {
    return (
      <section className="card">
        <h2>Asistente de control de gastos (opcional)</h2>
        <p className="vacio">
          El asistente IA está <strong>desactivado por defecto</strong> (modo
          100% offline). Cuando lo actives, solo recibe resúmenes agregados ya
          calculados por Rust — nunca extractos crudos ni IBANs.
        </p>
        <p className="subtitulo" style={{ marginBottom: "0.5rem" }}>
          Compatible con cualquier proveedor <strong>OpenAI-compatible</strong>:
        </p>
        <pre
          style={{
            background: "var(--bg)",
            border: "1px solid var(--border)",
            borderRadius: "8px",
            padding: "0.85rem",
            overflowX: "auto",
            fontSize: "0.82rem",
          }}
        >
{`# Opción 1: Ollama local (100% privado en tu equipo)
FINANZAS_LLM_URL="http://127.0.0.1:11434/v1" \\
FINANZAS_LLM_MODEL="llama3.2:3b" \\
cargo run -p servidor

# Opción 2: Gemini API (OpenAI-compatible, sin descargar modelos)
FINANZAS_LLM_URL="https://generativelanguage.googleapis.com/v1beta/openai" \\
FINANZAS_LLM_MODEL="gemini-3.8-flash" \\
FINANZAS_LLM_API_KEY="TU_CLAVE_AQUI" \\
cargo run -p servidor`}
        </pre>
      </section>
    );
  }

  async function enviar(texto: string) {
    const limpio = texto.trim();
    if (!limpio || cargando) return;

    const historialPrevio = mensajes;
    const nuevoHistorial: MensajeChat[] = [
      ...historialPrevio,
      { rol: "user", contenido: limpio },
    ];
    setMensajes(nuevoHistorial);
    setEntrada("");
    setError(null);
    setCargando(true);

    try {
      const res = await enviarMensajeAsistente(limpio, historialPrevio);
      setMensajes([
        ...nuevoHistorial,
        { rol: "assistant", contenido: res.respuesta },
      ]);
    } catch (err) {
      // No dejar un turno `user` colgado sin respuesta y restaurar la entrada para reintentar
      setMensajes(historialPrevio);
      setEntrada(limpio);
      setError(
        err instanceof Error ? err.message : "Error al consultar al asistente"
      );
    } finally {
      setCargando(false);
    }
  }

  return (
    <section className="card">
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
        <div>
          <h2 style={{ marginBottom: "0.15rem" }}>
            Asistente de control de gastos
          </h2>
          <p className="subtitulo">
            Modelo: <strong>{estado.modelo}</strong> ·{" "}
            {estado.proveedor_local
              ? "Motor local (100% en tu equipo)"
              : "API externa (solo cifras agregadas)"}
          </p>
        </div>
        {mensajes.length > 0 && (
          <button
            type="button"
            className="btn-sec"
            disabled={cargando}
            onClick={() => {
              setMensajes([]);
              setError(null);
            }}
          >
            Limpiar conversación
          </button>
        )}
      </div>

      <div
        style={{
          display: "flex",
          flexWrap: "wrap",
          gap: "0.45rem",
          marginBottom: "1rem",
        }}
      >
        {PREGUNTAS_RAPIDAS.map((p) => (
          <button
            key={p}
            type="button"
            className="btn-sec"
            disabled={cargando}
            onClick={() => void enviar(p)}
          >
            {p}
          </button>
        ))}
      </div>

      <div
        style={{
          display: "flex",
          flexDirection: "column",
          gap: "0.65rem",
          marginBottom: "1rem",
        }}
      >
        {mensajes.length === 0 ? (
          <p className="vacio">
            Pregunta cualquier duda sobre tus gastos, ahorro mensual o metas. El
            asistente responde apoyándose en tus cifras calculadas en Rust.
          </p>
        ) : (
          mensajes.map((m, i) => (
            <div
              key={i}
              style={{
                padding: "0.75rem 0.95rem",
                borderRadius: "8px",
                background:
                  m.rol === "user" ? "var(--bg)" : "var(--surface)",
                border: "1px solid var(--border)",
                whiteSpace: "pre-wrap",
              }}
            >
              <strong style={{ fontSize: "0.8rem", color: "var(--muted)" }}>
                {m.rol === "user" ? "Tú" : "Asistente"}
              </strong>
              <p style={{ margin: "0.25rem 0 0" }}>{m.contenido}</p>
            </div>
          ))
        )}
      </div>

      {error && <div className="alerta error">{error}</div>}

      <form
        className="fila-form"
        style={{ marginBottom: 0 }}
        onSubmit={(e) => {
          e.preventDefault();
          void enviar(entrada);
        }}
      >
        <label className="campo" style={{ flex: 1, minWidth: "240px" }}>
          Tu pregunta
          <input
            type="text"
            placeholder="Ej. ¿Cuánto tendría que recortar en ocio para llegar antes a mi meta?"
            value={entrada}
            disabled={cargando}
            onChange={(e) => setEntrada(e.target.value)}
          />
        </label>
        <button className="btn" type="submit" disabled={cargando}>
          {cargando ? "Pensando..." : "Enviar"}
        </button>
      </form>
    </section>
  );
}
