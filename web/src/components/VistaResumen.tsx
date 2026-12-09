import { useState } from "react";
import {
  AnalisisRecurrentes,
  ETIQUETA_BANCO,
  ETIQUETA_TIPO,
  Movimiento,
  Resumen,
  formatearDinero,
  obtenerResumen,
} from "../api";
import { GraficaMensual } from "./GraficaMensual";

interface Props {
  resumen: Resumen | null;
  recurrentes: AnalisisRecurrentes | null;
  movimientos: Movimiento[];
}

function rangoDeMes(mesIso: string): { desde: string; hasta: string } | null {
  const partes = mesIso.split("-");
  if (partes.length !== 2) return null;
  const anio = Number.parseInt(partes[0], 10);
  const mes = Number.parseInt(partes[1], 10);
  if (!Number.isFinite(anio) || !Number.isFinite(mes)) return null;
  const ultimoDia = new Date(anio, mes, 0).getDate();
  return {
    desde: `${partes[0]}-${partes[1]}-01`,
    hasta: `${partes[0]}-${partes[1]}-${String(ultimoDia).padStart(2, "0")}`,
  };
}

export function VistaResumen({
  resumen: resumenInicial,
  recurrentes,
  movimientos,
}: Props) {
  const [resumen, setResumen] = useState<Resumen | null>(resumenInicial);
  const [mesFiltro, setMesFiltro] = useState("");
  const [error, setError] = useState<string | null>(null);

  async function cambiarMes(valor: string) {
    setMesFiltro(valor);
    setError(null);
    try {
      const rango = valor ? rangoDeMes(valor) : null;
      const nuevo = await obtenerResumen(rango ?? undefined);
      setResumen(nuevo);
    } catch (err) {
      setError(
        err instanceof Error ? err.message : "Error al filtrar el periodo"
      );
    }
  }

  if (!resumen || resumen.total_movimientos === 0) {
    return (
      <section className="card">
        <h2>Resumen</h2>
        <p className="vacio">
          Todavía no hay movimientos importados. Ve a la pestaña{" "}
          <strong>Importar</strong> para cargar tus extractos.
        </p>
      </section>
    );
  }

  const gastosPorCategoria = resumen.por_categoria
    .filter((c) => c.gastos < 0)
    .sort((a, b) => a.gastos - b.gastos);
  const totalGastosAbs = gastosPorCategoria.reduce(
    (sum, item) => sum + Math.abs(item.gastos),
    0
  );
  const maxGastoAbs = gastosPorCategoria.reduce(
    (max, item) => Math.max(max, Math.abs(item.gastos)),
    1
  );

  return (
    <>
      <section className="card">
        <div
          className="fila-form"
          style={{ marginBottom: 0, justifyContent: "space-between" }}
        >
          <div>
            <h2 style={{ marginBottom: "0.2rem" }}>Mapa financiero real</h2>
            <p className="subtitulo">
              Solo cuenta movimientos <strong>operativos</strong> (
              {resumen.movimientos_operativos} de {resumen.total_movimientos}).
              Préstamos, traspasos e inversiones van aparte.
            </p>
          </div>
          <div className="fila-form" style={{ marginBottom: 0 }}>
            <label className="campo">
              Periodo (mes)
              <input
                type="month"
                value={mesFiltro}
                onChange={(e) => void cambiarMes(e.target.value)}
              />
            </label>
            {mesFiltro && (
              <button
                type="button"
                className="btn-sec"
                onClick={() => void cambiarMes("")}
              >
                Ver todo
              </button>
            )}
          </div>
        </div>
        {error && (
          <div className="alerta error" style={{ marginTop: "0.75rem" }}>
            {error}
          </div>
        )}
      </section>

      {resumen.capacidad_mensual.map((cap) => {
        const sobrante =
          cap.margen_libre_mensual - cap.gastos_variables_medios_mensuales;
        return (
          <section className="card card-destacada" key={`cap-${cap.divisa}`}>
            <h2>
              ¿Qué me puedo permitir? ({cap.divisa} · media de{" "}
              {cap.meses_analizados}{" "}
              {cap.meses_analizados === 1 ? "mes" : "meses"})
            </h2>
            <div className="grid-cards" style={{ marginBottom: "0.5rem" }}>
              <div>
                <p className="kpi-etiqueta">Ingresos medios / mes</p>
                <p className="kpi-valor positivo">
                  {formatearDinero(cap.ingresos_medios_mensuales, cap.divisa)}
                </p>
              </div>
              <div>
                <p className="kpi-etiqueta">Gastos fijos / mes</p>
                <p className="kpi-valor">
                  {formatearDinero(cap.gastos_fijos_mensuales, cap.divisa)}
                </p>
              </div>
              <div>
                <p className="kpi-etiqueta">Aportación metas / mes</p>
                <p className="kpi-valor">
                  {formatearDinero(cap.aportacion_metas_mensual, cap.divisa)}
                </p>
              </div>
              <div>
                <p className="kpi-etiqueta">Margen libre / mes</p>
                <p
                  className={`kpi-valor ${cap.margen_libre_mensual >= 0 ? "positivo" : "negativo"}`}
                >
                  {formatearDinero(cap.margen_libre_mensual, cap.divisa)}
                </p>
              </div>
            </div>
            <p className="subtitulo">
              Gasto variable medio actual:{" "}
              <strong>
                {formatearDinero(
                  cap.gastos_variables_medios_mensuales,
                  cap.divisa
                )}
                /mes
              </strong>{" "}
              ·{" "}
              {sobrante >= 0 ? (
                <span className="positivo">
                  Te sobran {formatearDinero(sobrante, cap.divisa)}/mes dentro
                  de tu margen.
                </span>
              ) : (
                <span className="negativo">
                  Te pasas en {formatearDinero(Math.abs(sobrante), cap.divisa)}
                  /mes respecto al margen para cumplir tus metas.
                </span>
              )}
            </p>
          </section>
        );
      })}

      {resumen.por_divisa.map((div) => (
        <div key={div.divisa} className="grid-cards">
          <div className="card">
            <p className="kpi-etiqueta">Ingresos reales ({div.divisa})</p>
            <p className="kpi-valor positivo">
              {formatearDinero(div.ingresos, div.divisa)}
            </p>
          </div>
          <div className="card">
            <p className="kpi-etiqueta">Gastos reales ({div.divisa})</p>
            <p className="kpi-valor negativo">
              {formatearDinero(div.gastos, div.divisa)}
            </p>
          </div>
          <div className="card">
            <p className="kpi-etiqueta">Ahorro neto ({div.divisa})</p>
            <p
              className={`kpi-valor ${div.neto >= 0 ? "positivo" : "negativo"}`}
            >
              {formatearDinero(div.neto, div.divisa)}
            </p>
          </div>
          <div className="card">
            <p className="kpi-etiqueta">Tasa de ahorro ({div.divisa})</p>
            <p className="kpi-valor">
              {div.tasa_ahorro_pct !== null ? `${div.tasa_ahorro_pct}%` : "—"}
            </p>
          </div>
        </div>
      ))}

      {!mesFiltro && <GraficaMensual movimientos={movimientos} />}

      <section className="card">
        <h2>Gastos operativos por categoría</h2>
        {gastosPorCategoria.length === 0 ? (
          <p className="vacio">No hay gastos operativos en el periodo.</p>
        ) : (
          gastosPorCategoria.map((cat) => {
            const pctBarra = Math.max(
              4,
              Math.round((Math.abs(cat.gastos) / maxGastoAbs) * 100)
            );
            const pctTotal =
              totalGastosAbs > 0
                ? Math.round((Math.abs(cat.gastos) / totalGastosAbs) * 100)
                : 0;
            return (
              <div
                key={`${cat.categoria}-${cat.divisa}`}
                className="barra-fila"
              >
                <span className="barra-etiqueta">
                  <span>
                    {cat.categoria} ({cat.divisa})
                  </span>
                  <span className="barra-pct">{pctTotal}%</span>
                </span>
                <div
                  className="barra-fondo"
                  role="progressbar"
                  aria-label={`${cat.categoria} ${formatearDinero(cat.gastos, cat.divisa)}`}
                  aria-valuenow={pctBarra}
                  aria-valuemin={0}
                  aria-valuemax={100}
                >
                  <div
                    className="barra-relleno"
                    style={{ width: `${pctBarra}%` }}
                  />
                </div>
                <span className="num negativo">
                  {formatearDinero(cat.gastos, cat.divisa)}
                </span>
              </div>
            );
          })
        )}
      </section>

      {resumen.excluidos.length > 0 && (
        <section className="card">
          <h2>Movimientos excluidos del flujo operativo</h2>
          <p className="vacio">
            No inflan tus ingresos ni tus gastos mensuales. Puedes reclasificar
            cualquier movimiento en 1 clic desde <strong>Movimientos</strong>.
          </p>
          <div className="tabla-wrap">
            <table>
              <thead>
                <tr>
                  <th>Tipo</th>
                  <th>Divisa</th>
                  <th className="num">Movimientos</th>
                  <th className="num">Entradas</th>
                  <th className="num">Salidas</th>
                  <th className="num">Neto</th>
                </tr>
              </thead>
              <tbody>
                {resumen.excluidos.map((ex) => (
                  <tr key={`${ex.tipo}-${ex.divisa}`}>
                    <td>{ETIQUETA_TIPO[ex.tipo]}</td>
                    <td>{ex.divisa}</td>
                    <td className="num">{ex.movimientos}</td>
                    <td className="num">
                      {formatearDinero(ex.entradas, ex.divisa)}
                    </td>
                    <td className="num">
                      {formatearDinero(ex.salidas, ex.divisa)}
                    </td>
                    <td className="num">
                      {formatearDinero(ex.neto, ex.divisa)}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </section>
      )}

      <section className="card">
        <h2>Desglose operativo por banco</h2>
        <div className="tabla-wrap">
          <table>
            <thead>
              <tr>
                <th>Banco</th>
                <th>Divisa</th>
                <th className="num">Movimientos</th>
                <th className="num">Ingresos</th>
                <th className="num">Gastos</th>
                <th className="num">Neto</th>
              </tr>
            </thead>
            <tbody>
              {resumen.por_banco.map((b) => (
                <tr key={`${b.banco}-${b.divisa}`}>
                  <td>{ETIQUETA_BANCO[b.banco]}</td>
                  <td>{b.divisa}</td>
                  <td className="num">{b.movimientos}</td>
                  <td className="num positivo">
                    {formatearDinero(b.ingresos, b.divisa)}
                  </td>
                  <td className="num negativo">
                    {formatearDinero(b.gastos, b.divisa)}
                  </td>
                  <td className="num">{formatearDinero(b.neto, b.divisa)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </section>

      {recurrentes && (
        <section className="card">
          <h2>Gastos fijos vs variables y recurrentes</h2>
          {recurrentes.por_divisa.length > 0 && (
            <div className="tabla-wrap">
              <table>
                <thead>
                  <tr>
                    <th>Divisa</th>
                    <th className="num">Gastos fijos</th>
                    <th className="num">Gastos variables</th>
                    <th className="num">Ingresos recurrentes</th>
                  </tr>
                </thead>
                <tbody>
                  {recurrentes.por_divisa.map((d) => (
                    <tr key={d.divisa}>
                      <td>{d.divisa}</td>
                      <td className="num">
                        {formatearDinero(d.gastos_fijos, d.divisa)}
                      </td>
                      <td className="num">
                        {formatearDinero(d.gastos_variables, d.divisa)}
                      </td>
                      <td className="num positivo">
                        {formatearDinero(d.ingresos_recurrentes, d.divisa)}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}

          {recurrentes.recurrentes.length === 0 ? (
            <p className="vacio">
              Aún no se han detectado pagos recurrentes mensuales (hacen falta al
              menos 2 meses de histórico).
            </p>
          ) : (
            <div className="tabla-wrap" style={{ marginTop: "0.75rem" }}>
              <table>
                <thead>
                  <tr>
                    <th>Concepto</th>
                    <th className="num">Ocurrencias</th>
                    <th className="num">Media mensual</th>
                    <th className="num">Coste anual est.</th>
                  </tr>
                </thead>
                <tbody>
                  {recurrentes.recurrentes.map((r) => (
                    <tr
                      key={`${r.concepto_normalizado}-${r.divisa}-${r.es_ingreso}`}
                    >
                      <td>{r.concepto_normalizado}</td>
                      <td className="num">{r.ocurrencias}</td>
                      <td className="num">
                        {formatearDinero(r.importe_medio, r.divisa)}
                      </td>
                      <td className="num">
                        {formatearDinero(r.coste_anual_estimado, r.divisa)}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </section>
      )}
    </>
  );
}
