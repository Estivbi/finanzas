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
import {
  IconoAsistente,
  IconoEscudo,
  IconoImportar,
  IconoLuna,
  IconoMetas,
  IconoMovimientos,
  IconoReglas,
  IconoResumen,
  IconoSol,
  IconoSugerencias,
} from "./components/Iconos";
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

type Tema = "light" | "dark";

const PESTANAS: {
  id: Pestana;
  etiqueta: string;
  Icono: React.ComponentType<{ size?: number }>;
}[] = [
  { id: "resumen", etiqueta: "Resumen", Icono: IconoResumen },
  { id: "movimientos", etiqueta: "Movimientos", Icono: IconoMovimientos },
  { id: "importar", etiqueta: "Importar", Icono: IconoImportar },
  { id: "metas", etiqueta: "Metas", Icono: IconoMetas },
  { id: "sugerencias", etiqueta: "Sugerencias", Icono: IconoSugerencias },
  { id: "asistente", etiqueta: "Asistente", Icono: IconoAsistente },
  { id: "reglas", etiqueta: "Reglas", Icono: IconoReglas },
];

function temaInicial(): Tema {
  try {
    const guardado = window.localStorage.getItem("finanzas_tema");
    if (guardado === "light" || guardado === "dark") {
      return guardado;
    }
    if (window.matchMedia?.("(prefers-color-scheme: dark)").matches) {
      return "dark";
    }
  } catch {
    // Fallback seguro si localStorage no está disponible
  }
  return "light";
}

export function App() {
  const [tema, setTema] = useState<Tema>(temaInicial);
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

  useEffect(() => {
    document.documentElement.setAttribute("data-tema", tema);
    try {
      window.localStorage.setItem("finanzas_tema", tema);
    } catch {
      // Ignora si el navegador bloquea storage
    }
  }, [tema]);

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
        <div className="cabecera-top">
          <div className="marca">
            <div className="marca-logo" aria-hidden="true">
              €
            </div>
            <div>
              <h1>finanzas · Stibios</h1>
              <p className="subtitulo">
                BBVA, Revolut y Trade Republic · Sin nube ni telemetría
              </p>
            </div>
          </div>

          <div className="cabecera-acciones">
            <span className="pill-privacidad" title="Escucha solo en 127.0.0.1">
              <IconoEscudo size={14} />
              127.0.0.1 · Local
            </span>

            <button
              type="button"
              className="btn-tema"
              onClick={() => setTema((t) => (t === "dark" ? "light" : "dark"))}
              aria-label={
                tema === "dark"
                  ? "Cambiar a modo claro"
                  : "Cambiar a modo oscuro"
              }
            >
              {tema === "dark" ? <IconoSol size={15} /> : <IconoLuna size={15} />}
              {tema === "dark" ? "Claro" : "Oscuro"}
            </button>
          </div>
        </div>

        <nav className="tabs" role="tablist" aria-label="Secciones principales">
          {PESTANAS.map(({ id, etiqueta, Icono }) => (
            <button
              key={id}
              type="button"
              role="tab"
              aria-selected={pestana === id}
              className="tab"
              onClick={() => setPestana(id)}
            >
              <Icono size={15} />
              <span>{etiqueta}</span>
              {id === "sugerencias" && sugerencias.length > 0 && (
                <span className="tab-contador">{sugerencias.length}</span>
              )}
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
            movimientos={movimientos}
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
