import { Fragment, ReactNode, useEffect, useRef, useState } from "react";
import {
  EstadoAsistente,
  MensajeChat,
  enviarMensajeAsistente,
} from "../api";

interface Props {
  estado: EstadoAsistente | null;
}

interface MensajeVisual extends MensajeChat {
  herramientas?: string[];
}

const PREGUNTAS_RAPIDAS = [
  "¿Cuál es mi capacidad de ahorro real tras gastos fijos?",
  "¿Dónde puedo recortar gastos sin descuidar mis metas?",
  "¿Me puedo permitir una compra de 1.800 €?",
];

/** Renderizado seguro de inline Markdown (`**negrita**` y `` `código` ``) sin innerHTML. */
function renderInline(texto: string): ReactNode[] {
  const tokens = texto.split(/(\*\*[^*]+\*\*|`[^`]+`)/g);
  return tokens.map((tok, idx) => {
    if (tok.startsWith("**") && tok.endsWith("**") && tok.length > 4) {
      return <strong key={idx}>{tok.slice(2, -2)}</strong>;
    }
    if (tok.startsWith("`") && tok.endsWith("`") && tok.length > 2) {
      return <code key={idx}>{tok.slice(1, -1)}</code>;
    }
    return <Fragment key={idx}>{tok}</Fragment>;
  });
}

/** Renderizado ligero de bloques Markdown (títulos, listas y párrafos) sin librerías externas. */
function RenderMarkdown({ texto }: { texto: string }) {
  const lineas = texto.replace(/\r\n/g, "\n").split("\n");
  const bloques: ReactNode[] = [];
  let i = 0;

  while (i < lineas.length) {
    const linea = lineas[i].trim();
    if (!linea) {
      i += 1;
      continue;
    }

    if (/^#{1,3}\s+/.test(linea)) {
      const titulo = linea.replace(/^#{1,3}\s+/, "");
      bloques.push(<h4 key={`h-${i}`}>{renderInline(titulo)}</h4>);
      i += 1;
      continue;
    }

    if (/^[-*•]\s+/.test(linea)) {
      const items: ReactNode[] = [];
      while (i < lineas.length && /^[-*•]\s+/.test(lineas[i].trim())) {
        items.push(
          <li key={`ul-${i}`}>
            {renderInline(lineas[i].trim().replace(/^[-*•]\s+/, ""))}
          </li>
        );
        i += 1;
      }
      bloques.push(<ul key={`ulb-${i}`}>{items}</ul>);
      continue;
    }

    if (/^\d+\.\s+/.test(linea)) {
      const items: ReactNode[] = [];
      while (i < lineas.length && /^\d+\.\s+/.test(lineas[i].trim())) {
        items.push(
          <li key={`ol-${i}`}>
            {renderInline(lineas[i].trim().replace(/^\d+\.\s+/, ""))}
          </li>
        );
        i += 1;
      }
      bloques.push(<ol key={`olb-${i}`}>{items}</ol>);
      continue;
    }

    bloques.push(<p key={`p-${i}`}>{renderInline(linea)}</p>);
    i += 1;
  }

  return <div className="chat-md">{bloques}</div>;
}

export function VistaAsistente({ estado }: Props) {
  const [mensajes, setMensajes] = useState<MensajeVisual[]>([]);
  const [entrada, setEntrada] = useState("");
  const [cargando, setCargando] = useState(false);
  const [copiadoIdx, setCopiadoIdx] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);
  const finRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    finRef.current?.scrollIntoView({ behavior: "smooth" });
  }, [mensajes, cargando]);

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
          100% offline). Cuando lo actives en <code>.env</code>, solo recibe
          resúmenes agregados anónimos ya calculados por Rust — nunca extractos
          crudos, nombres ni IBANs.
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
{`# Copia .env.example a .env y elige tu proveedor:

# Opción 1: Ollama local (100% privado en tu equipo)
FINANZAS_LLM_URL=http://127.0.0.1:11434/v1
FINANZAS_LLM_MODEL=llama3.2:3b

# Opción 2: Gemini API (OpenAI-compatible)
FINANZAS_LLM_URL=https://generativelanguage.googleapis.com/v1beta/openai
FINANZAS_LLM_MODEL=gemini-flash-lite-latest
FINANZAS_LLM_API_KEY=TU_CLAVE_AQUI`}
        </pre>
      </section>
    );
  }

  async function enviar(texto: string) {
    const limpio = texto.trim();
    if (!limpio || cargando) return;

    const historialPrevio = mensajes;
    const historialApi: MensajeChat[] = historialPrevio.map(
      ({ rol, contenido }) => ({ rol, contenido })
    );
    const nuevoHistorial: MensajeVisual[] = [
      ...historialPrevio,
      { rol: "user", contenido: limpio },
    ];
    setMensajes(nuevoHistorial);
    setEntrada("");
    setError(null);
    setCargando(true);

    try {
      const res = await enviarMensajeAsistente(limpio, historialApi);
      setMensajes([
        ...nuevoHistorial,
        {
          rol: "assistant",
          contenido: res.respuesta,
          herramientas: res.herramientas,
        },
      ]);
    } catch (err) {
      setMensajes(historialPrevio);
      setEntrada(limpio);
      setError(
        err instanceof Error ? err.message : "Error al consultar al asistente"
      );
    } finally {
      setCargando(false);
    }
  }

  async function copiar(texto: string, idx: number) {
    try {
      await navigator.clipboard.writeText(texto);
      setCopiadoIdx(idx);
      window.setTimeout(() => {
        setCopiadoIdx((actual) => (actual === idx ? null : actual));
      }, 1500);
    } catch {
      // Sin permisos de portapapeles
    }
  }

  return (
    <section className="card chat-shell">
      <div
        style={{
          display: "flex",
          justifyContent: "space-between",
          alignItems: "center",
          gap: "0.75rem",
          flexWrap: "wrap",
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
              : "API externa (solo cifras agregadas anónimas)"}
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
            Nueva conversación
          </button>
        )}
      </div>

      <div style={{ display: "flex", flexWrap: "wrap", gap: "0.45rem" }}>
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

      <div className="chat-lista" aria-live="polite">
        {mensajes.length === 0 && !cargando ? (
          <p className="vacio">
            Pregunta cualquier duda sobre tus gastos, tu capacidad de ahorro o
            tus metas. Cada respuesta se apoya en los cálculos exactos de Rust.
          </p>
        ) : (
          mensajes.map((m, i) => (
            <div key={i} className={`chat-fila ${m.rol}`}>
              {m.rol === "assistant" && (
                <span className="chat-avatar" aria-hidden="true">
                  IA
                </span>
              )}
              <div className="chat-burbuja">
                {m.rol === "assistant" &&
                  m.herramientas &&
                  m.herramientas.length > 0 && (
                    <details className="chat-tools">
                      <summary>
                        ✓ Cálculos Rust verificados ({m.herramientas.length})
                      </summary>
                      <ul>
                        {m.herramientas.map((h, hi) => (
                          <li key={hi}>{h}</li>
                        ))}
                      </ul>
                    </details>
                  )}

                {m.rol === "assistant" ? (
                  <RenderMarkdown texto={m.contenido} />
                ) : (
                  <p style={{ margin: 0, whiteSpace: "pre-wrap" }}>
                    {m.contenido}
                  </p>
                )}

                {m.rol === "assistant" && (
                  <div className="chat-acciones">
                    <button
                      type="button"
                      className="btn-sec"
                      onClick={() => void copiar(m.contenido, i)}
                    >
                      {copiadoIdx === i ? "✓ Copiado" : "Copiar"}
                    </button>
                  </div>
                )}
              </div>
            </div>
          ))
        )}

        {cargando && (
          <div className="chat-fila assistant">
            <span className="chat-avatar" aria-hidden="true">
              IA
            </span>
            <div className="chat-burbuja">
              <div className="chat-dots" aria-label="Generando respuesta">
                <span />
                <span />
                <span />
              </div>
            </div>
          </div>
        )}
        <div ref={finRef} />
      </div>

      {error && <div className="alerta error">{error}</div>}

      <form
        className="chat-composer"
        onSubmit={(e) => {
          e.preventDefault();
          void enviar(entrada);
        }}
      >
        <textarea
          aria-label="Escribe tu pregunta sobre finanzas"
          placeholder="Escribe tu pregunta... (Enter para enviar, Shift+Enter para nueva línea)"
          value={entrada}
          disabled={cargando}
          rows={1}
          onChange={(e) => setEntrada(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter" && !e.shiftKey) {
              e.preventDefault();
              void enviar(entrada);
            }
          }}
        />
        <button className="btn" type="submit" disabled={cargando}>
          {cargando ? "Enviando..." : "Enviar"}
        </button>
      </form>
    </section>
  );
}
