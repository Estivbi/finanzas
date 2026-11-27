import { useCallback, useEffect, useState } from "react";
import {
  AnalisisRecurrentes,
  EstadoAsistente,
  MetaConProyeccion,
  Movimiento,
  Regla,
  Resumen,
  Sugerencia,
  obtenerEstadoAsistente,
  obtenerMetas,
  obtenerMovimientos,
  obtenerRecurrentes,
  obtenerReglas,
  obtenerResumen,
  obtenerSugerencias,
} from "./api";
import { VistaAsistente } from "./components/VistaAsistente";
import { VistaImportar } from "./components/VistaImportar";
import { VistaMetas } from "./components/VistaMetas";
import { VistaMovimientos } from "./components/VistaMovimientos";
import { VistaReglas } from "./components/VistaReglas";
import { VistaResumen } from "./components/VistaResumen";
import { VistaSugerencias } from "./components/VistaSugerencias";

type Pestana =
  | "resumen"
  | "movimientos"
  | "importar"
  | "metas"
  | "sugerencias"
  | "asistente"
  | "reglas";

const PESTANAS: { id: Pestana; etiqueta: string }[] = [
  { id: "resumen", etiqueta: "Resumen" },
  { id: "movimientos", etiqueta: "Movimientos" },
  { id: "importar", etiqueta: "Importar" },
  { id: "metas", etiqueta: "Metas" },
  { id: "sugerencias", etiqueta: "Sugerencias" },
  { id: "asistente", etiqueta: "Asistente" },
  { id: "reglas", etiqueta: "Reglas" },
];

export function App() {
  const [pestana, setPestana] = useState<Pestana>("resumen");
  const [resumen, setResumen] = useState<Resumen | null>(null);
  const [recurrentes, setRecurrentes] = useState<AnalisisRecurrentes | null>(
    null
  );
  const [movimientos, setMovimientos] = useState<Movimiento[]>([]);
  const [metas, setMetas] = useState<MetaConProyeccion[]>([]);
  const [reglas, setReglas] = useState<Regla[]>([]);
  const [sugerencias, setSugerencias] = useState<Sugerencia[]>([]);
  const [estadoAsistente, setEstadoAsistente] =
    useState<EstadoAsistente | null>(null);
  const [error, setError] = useState<string | null>(null);

  const recargarTodo = useCallback(async () => {
    setError(null);
    try {
      const [res, rec, movs, ms, regs, sugs, estIa] = await Promise.all([
        obtenerResumen(),
        obtenerRecurrentes(),
        obtenerMovimientos(),
        obtenerMetas(),
        obtenerReglas(),
        obtenerSugerencias(),
        obtenerEstadoAsistente(),
      ]);
      setResumen(res);
      setRecurrentes(rec);
      setMovimientos(movs);
      setMetas(ms);
      setReglas(regs);
      setSugerencias(sugs);
      setEstadoAsistente(estIa);
    } catch (err) {
      setError(
        err instanceof Error
          ? err.message
          : "No se pudo conectar con el servidor local."
      );
    }
  }, []);

  useEffect(() => {
    void recargarTodo();
  }, [recargarTodo]);

  return (
    <div className="contenedor">
      <header className="cabecera">
        <div>
          <h1>finanzas · Stibios</h1>
          <p className="subtitulo">
            Local y privado (127.0.0.1) · BBVA, Revolut y Trade Republic
          </p>
        </div>

        <nav className="tabs" role="tablist" aria-label="Secciones principales">
          {PESTANAS.map((t) => (
            <button
              key={t.id}
              type="button"
              role="tab"
              aria-selected={pestana === t.id}
              className="tab"
              onClick={() => setPestana(t.id)}
            >
              {t.etiqueta}
            </button>
          ))}
        </nav>
      </header>

      {error && <div className="alerta error">{error}</div>}

      <main>
        {pestana === "resumen" && (
          <VistaResumen
            key={`${resumen?.total_movimientos ?? 0}-${resumen?.movimientos_operativos ?? 0}`}
            resumen={resumen}
            recurrentes={recurrentes}
          />
        )}
        {pestana === "movimientos" && (
          <VistaMovimientos
            key={movimientos.length}
            movimientos={movimientos}
            onCambio={recargarTodo}
          />
        )}
        {pestana === "importar" && <VistaImportar onImportado={recargarTodo} />}
        {pestana === "metas" && (
          <VistaMetas metas={metas} onCambio={recargarTodo} />
        )}
        {pestana === "sugerencias" && (
          <VistaSugerencias sugerencias={sugerencias} />
        )}
        {pestana === "asistente" && (
          <VistaAsistente estado={estadoAsistente} />
        )}
        {pestana === "reglas" && (
          <VistaReglas reglas={reglas} onCambio={recargarTodo} />
        )}
      </main>
    </div>
  );
}
