// Lógica pura del selector de periodo (año y mes) del resumen.
//
// Vive aparte de los componentes para poder probarla con `node --test` sin añadir
// ninguna dependencia de test, y sin importar nada de `api.ts` (que hace `fetch`).
// El backend no cambia: `/resumen` ya acepta `desde` y `hasta`.

/** `anio: null` significa "todo el histórico"; `mes: null`, "el año entero". */
export interface Periodo {
  anio: number | null;
  mes: number | null;
}

const MESES = [
  "ene", "feb", "mar", "abr", "may", "jun",
  "jul", "ago", "sep", "oct", "nov", "dic",
];

const dos = (n: number) => String(n).padStart(2, "0");

/** Rango `desde`/`hasta` (ambos inclusivos) o `undefined` si no hay que limitar. */
export function rangoDePeriodo(
  p: Periodo
): { desde: string; hasta: string } | undefined {
  if (p.anio === null) return undefined;
  if (p.mes === null) {
    return { desde: `${p.anio}-01-01`, hasta: `${p.anio}-12-31` };
  }
  // Día 0 del mes siguiente = último día de este; resuelve bisiestos sin tablas.
  const ultimo = new Date(p.anio, p.mes, 0).getDate();
  return {
    desde: `${p.anio}-${dos(p.mes)}-01`,
    hasta: `${p.anio}-${dos(p.mes)}-${dos(ultimo)}`,
  };
}

/** Años con datos, del más reciente al más antiguo. Ignora fechas mal formadas. */
export function aniosDisponibles(fechas: string[]): number[] {
  const anios = new Set<number>();
  for (const f of fechas) {
    if (/^\d{4}-\d{2}-\d{2}/.test(f)) anios.add(Number.parseInt(f.slice(0, 4), 10));
  }
  return [...anios].sort((a, b) => b - a);
}

/** Primera y última fecha de los datos (formato ISO, ordenable como texto). */
export function rangoDeFechas(
  fechas: string[]
): { min: string; max: string } | undefined {
  const validas = fechas.filter((f) => /^\d{4}-\d{2}-\d{2}/.test(f)).sort();
  if (validas.length === 0) return undefined;
  return { min: validas[0].slice(0, 10), max: validas[validas.length - 1].slice(0, 10) };
}

/**
 * Periodo con el que abre la vista. El año en curso si tiene datos; si todavía no
 * (p. ej. enero, antes de importar), el último año con datos, para no abrir vacía.
 * `anios` viene ordenado de más reciente a más antiguo.
 */
export function periodoPorDefecto(anioActual: number, anios: number[]): Periodo {
  if (anios.length === 0) return { anio: null, mes: null };
  return { anio: anios.includes(anioActual) ? anioActual : anios[0], mes: null };
}

function mesAnio(fechaIso: string): string {
  const mes = Number.parseInt(fechaIso.slice(5, 7), 10);
  return `${MESES[mes - 1] ?? "?"} ${fechaIso.slice(0, 4)}`;
}

/** Texto corto que acompaña a cada cifra para que se sepa qué periodo suma. */
export function etiquetaPeriodo(
  p: Periodo,
  datos?: { min: string; max: string }
): string {
  if (p.anio === null) {
    return datos
      ? `todo el histórico (${mesAnio(datos.min)} – ${mesAnio(datos.max)})`
      : "todo el histórico";
  }
  return p.mes === null ? String(p.anio) : `${MESES[p.mes - 1] ?? "?"} ${p.anio}`;
}
