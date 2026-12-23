// Cliente HTTP tipado contra la API local en 127.0.0.1.
// Todos los importes llegan y se envían como enteros en céntimos.

export type Banco = "revolut" | "bbva" | "trade_republic" | "otro";
export type TipoMovimiento =
  | "operativo"
  | "traspaso"
  | "inversion"
  | "extraordinario";

export const ETIQUETA_TIPO: Record<TipoMovimiento, string> = {
  operativo: "Operativo",
  traspaso: "Traspaso",
  inversion: "Inversión",
  extraordinario: "Extraordinario",
};

export interface Movimiento {
  id: number;
  banco: Banco;
  cuenta: string;
  /** Fecha con la que cuenta: la del banco, o el último día del mes imputado. */
  fecha: string;
  /** Fecha real del extracto. */
  fecha_banco: string;
  /** `AAAA-MM` al que el usuario ha movido el movimiento, o `null` si cuenta en el suyo. */
  mes_imputado: string | null;
  importe: number;
  comision: number;
  divisa: string;
  concepto: string;
  categoria: string | null;
  tipo: TipoMovimiento;
  huella: string;
}

export interface ErrorFila {
  fila: number;
  columna: string;
  motivo: string;
}

export interface RespuestaImportar {
  importados: number;
  duplicados: number;
  omitidos: number;
  errores: ErrorFila[];
}

export interface ResumenDivisa {
  divisa: string;
  ingresos: number;
  gastos: number;
  neto: number;
  tasa_ahorro_pct: number | null;
  movimientos: number;
}

export interface ResumenBanco {
  banco: Banco;
  divisa: string;
  ingresos: number;
  gastos: number;
  neto: number;
  movimientos: number;
}

export interface ResumenCategoria {
  categoria: string;
  divisa: string;
  ingresos: number;
  gastos: number;
  neto: number;
  movimientos: number;
}

export interface ResumenExcluidos {
  tipo: TipoMovimiento;
  divisa: string;
  entradas: number;
  salidas: number;
  neto: number;
  movimientos: number;
}

export interface CapacidadMensual {
  divisa: string;
  meses_analizados: number;
  ingresos_medios_mensuales: number;
  gastos_fijos_mensuales: number;
  gastos_variables_medios_mensuales: number;
  aportacion_metas_mensual: number;
  margen_libre_mensual: number;
}

export interface Resumen {
  total_movimientos: number;
  movimientos_operativos: number;
  por_divisa: ResumenDivisa[];
  por_banco: ResumenBanco[];
  por_categoria: ResumenCategoria[];
  excluidos: ResumenExcluidos[];
  capacidad_mensual: CapacidadMensual[];
}

export interface Recurrente {
  concepto_normalizado: string;
  divisa: string;
  es_ingreso: boolean;
  importe_medio: number;
  ocurrencias: number;
  ultima_fecha: string;
  coste_anual_estimado: number;
}

export interface TotalesFijoVariable {
  divisa: string;
  gastos_fijos: number;
  gastos_variables: number;
  ingresos_recurrentes: number;
}

export interface AnalisisRecurrentes {
  recurrentes: Recurrente[];
  por_divisa: TotalesFijoVariable[];
}

export type EstadoMeta = "completada" | "en_camino" | "justo" | "atrasada";

export interface ProyeccionMeta {
  restante: number;
  meses_restantes: number;
  aportacion_mensual_necesaria: number;
  ahorro_mensual_estimado: number;
  meses_estimados_al_ritmo_actual: number | null;
  fecha_estimada: string | null;
  estado: EstadoMeta;
}

export interface MetaConProyeccion {
  id: number;
  nombre: string;
  objetivo: number;
  ahorrado: number;
  divisa: string;
  fecha_objetivo: string;
  proyeccion: ProyeccionMeta;
}

export interface Regla {
  id: number;
  patron: string;
  categoria: string;
  prioridad: number;
}

export interface RespuestaRegla {
  regla: Regla;
  movimientos_actualizados: number;
}

export type TipoSugerencia =
  | "desvio_categoria"
  | "recurrentes_anuales"
  | "simulacion_meta";

export interface Sugerencia {
  tipo: TipoSugerencia;
  titulo: string;
  explicacion: string;
  divisa: string;
  impacto_estimado: number;
  evidencia: string[];
}

export interface EstadoAsistente {
  activo: boolean;
  modelo: string | null;
  proveedor_local: boolean;
}

export interface MensajeChat {
  rol: "user" | "assistant";
  contenido: string;
}

export const ETIQUETA_BANCO: Record<Banco, string> = {
  revolut: "Revolut",
  bbva: "BBVA",
  trade_republic: "Trade Republic",
  otro: "Otro banco",
};

/** Formatea céntimos enteros en formato español sin pasar por `f64`. */
export function formatearDinero(centimos: number, divisa: string): string {
  const signo = centimos < 0 ? "-" : "";
  const abs = Math.abs(Math.trunc(centimos));
  const euros = Math.floor(abs / 100);
  const dec = String(abs % 100).padStart(2, "0");
  const miles = euros.toString().replace(/\B(?=(\d{3})+(?!\d))/g, ".");
  const simbolo = divisa === "EUR" ? "€" : divisa;
  return `${signo}${miles},${dec} ${simbolo}`;
}

/** Convierte texto decimal (`"12000,50"` o `"12000.50"`) a céntimos enteros exactos. */
export function parsearEurosACentimos(texto: string): number | null {
  const limpio = texto.trim().replace(",", ".");
  if (!/^\d+(\.\d{1,2})?$/.test(limpio)) {
    return null;
  }
  const [entera, dec = ""] = limpio.split(".");
  const decNorm = dec.padEnd(2, "0");
  return Number.parseInt(entera, 10) * 100 + Number.parseInt(decNorm, 10);
}

async function pedirJson<T>(url: string, opciones?: RequestInit): Promise<T> {
  const resp = await fetch(url, opciones);
  if (!resp.ok) {
    let detalle = `Error HTTP ${resp.status}`;
    try {
      const cuerpo = (await resp.json()) as { error?: string };
      if (cuerpo.error) detalle = cuerpo.error;
    } catch {
      // Mantiene el mensaje genérico si la respuesta no es JSON
    }
    throw new Error(detalle);
  }
  return (await resp.json()) as T;
}

export interface MapeoCsvGenerico {
  cuenta: string;
  col_fecha: string;
  col_concepto: string;
  col_importe: string;
  col_divisa?: string;
  divisa?: string;
}

export function importarArchivo(
  banco: Banco,
  contenido: ArrayBuffer,
  mapeo?: MapeoCsvGenerico
): Promise<RespuestaImportar> {
  const params = new URLSearchParams({ banco });
  if (banco === "otro" && mapeo) {
    if (mapeo.cuenta.trim()) params.set("cuenta", mapeo.cuenta.trim());
    params.set("col_fecha", mapeo.col_fecha);
    params.set("col_concepto", mapeo.col_concepto);
    params.set("col_importe", mapeo.col_importe);
    if (mapeo.col_divisa?.trim()) params.set("col_divisa", mapeo.col_divisa.trim());
    if (mapeo.divisa?.trim()) params.set("divisa", mapeo.divisa.trim().toUpperCase());
  }
  return pedirJson<RespuestaImportar>(`/importar?${params.toString()}`, {
    method: "POST",
    headers: { "Content-Type": "application/octet-stream" },
    body: contenido,
  });
}

export function obtenerMovimientos(filtros?: {
  banco?: string;
  categoria?: string;
  tipo?: string;
  desde?: string;
  hasta?: string;
}): Promise<Movimiento[]> {
  const params = new URLSearchParams();
  if (filtros?.banco) params.set("banco", filtros.banco);
  if (filtros?.categoria) params.set("categoria", filtros.categoria);
  if (filtros?.tipo) params.set("tipo", filtros.tipo);
  if (filtros?.desde) params.set("desde", filtros.desde);
  if (filtros?.hasta) params.set("hasta", filtros.hasta);
  const qs = params.toString();
  return pedirJson<Movimiento[]>(qs ? `/movimientos?${qs}` : "/movimientos");
}

export function actualizarTipoMovimiento(
  id: number,
  tipo: TipoMovimiento
): Promise<Movimiento> {
  return pedirJson<Movimiento>(`/movimientos/${id}/tipo`, {
    method: "PATCH",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ tipo }),
  });
}

export function corregirCategoria(
  id: number,
  categoria: string,
  recordar: boolean
): Promise<Movimiento> {
  return pedirJson<Movimiento>(`/movimientos/${id}/categoria`, {
    method: "PATCH",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ categoria, recordar }),
  });
}

export function obtenerResumen(filtros?: {
  desde?: string;
  hasta?: string;
}): Promise<Resumen> {
  const params = new URLSearchParams();
  if (filtros?.desde) params.set("desde", filtros.desde);
  if (filtros?.hasta) params.set("hasta", filtros.hasta);
  const qs = params.toString();
  return pedirJson<Resumen>(qs ? `/resumen?${qs}` : "/resumen");
}

export function obtenerRecurrentes(): Promise<AnalisisRecurrentes> {
  return pedirJson<AnalisisRecurrentes>("/recurrentes");
}

export function obtenerMetas(): Promise<MetaConProyeccion[]> {
  return pedirJson<MetaConProyeccion[]>("/metas");
}

export function guardarMeta(payload: {
  nombre: string;
  objetivo: number;
  ahorrado: number;
  divisa: string;
  fecha_objetivo: string;
}): Promise<MetaConProyeccion> {
  return pedirJson<MetaConProyeccion>("/metas", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(payload),
  });
}

export function obtenerReglas(): Promise<Regla[]> {
  return pedirJson<Regla[]>("/reglas");
}

export function guardarRegla(payload: {
  patron: string;
  categoria: string;
  prioridad: number;
}): Promise<RespuestaRegla> {
  return pedirJson<RespuestaRegla>("/reglas", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(payload),
  });
}

export function imputarMesMovimiento(
  id: number,
  mes: string | null
): Promise<Movimiento> {
  return pedirJson<Movimiento>(`/movimientos/${id}/mes`, {
    method: "PATCH",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ mes }),
  });
}

export interface PatronTipo {
  id: number;
  patron: string;
  tipo: TipoMovimiento;
}

export interface ResumenReclasificacion {
  tipos: number;
  categorias_regla: number;
  categorias_recurrentes: number;
}

export function listarPatronesTipo(): Promise<PatronTipo[]> {
  return pedirJson<PatronTipo[]>("/patrones-tipo");
}

export function guardarPatronTipo(payload: {
  patron: string;
  tipo: TipoMovimiento;
}): Promise<PatronTipo> {
  return pedirJson<PatronTipo>("/patrones-tipo", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(payload),
  });
}

// El borrado responde 204 sin cuerpo, por eso no pasa por `pedirJson`.
export async function borrarPatronTipo(id: number): Promise<void> {
  const resp = await fetch(`/patrones-tipo/${id}`, { method: "DELETE" });
  if (!resp.ok) {
    throw new Error(
      resp.status === 404 ? "El patrón ya no existe" : `Error HTTP ${resp.status}`
    );
  }
}

export function reclasificarTodo(): Promise<ResumenReclasificacion> {
  return pedirJson<ResumenReclasificacion>("/reclasificar", { method: "POST" });
}

export function obtenerSugerencias(): Promise<Sugerencia[]> {
  return pedirJson<Sugerencia[]>("/sugerencias");
}

export function obtenerEstadoAsistente(): Promise<EstadoAsistente> {
  return pedirJson<EstadoAsistente>("/asistente/estado");
}

export interface RespuestaAsistente {
  respuesta: string;
  herramientas?: string[];
}

export function enviarMensajeAsistente(
  mensaje: string,
  historial: MensajeChat[]
): Promise<RespuestaAsistente> {
  return pedirJson<RespuestaAsistente>("/asistente/chat", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ mensaje, historial }),
  });
}
