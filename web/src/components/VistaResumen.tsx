import {
  AnalisisRecurrentes,
  ETIQUETA_BANCO,
  Resumen,
  formatearDinero,
} from "../api";

interface Props {
  resumen: Resumen | null;
  recurrentes: AnalisisRecurrentes | null;
}

export function VistaResumen({ resumen, recurrentes }: Props) {
  if (!resumen || resumen.total_movimientos === 0) {
    return (
      <section className="card">
        <h2>Resumen</h2>
        <p className="vacio">
          Todavía no hay movimientos importados. Ve a la pestaña{" "}
          <strong>Importar</strong> para cargar tu primer CSV.
        </p>
      </section>
    );
  }

  const gastosPorCategoria = resumen.por_categoria
    .filter((c) => c.gastos < 0)
    .sort((a, b) => a.gastos - b.gastos);
  const maxGastoAbs = gastosPorCategoria.reduce(
    (max, item) => Math.max(max, Math.abs(item.gastos)),
    1
  );

  return (
    <>
      {resumen.por_divisa.map((div) => (
        <div key={div.divisa}>
          <div className="grid-cards">
            <div className="card">
              <p className="kpi-etiqueta">Ingresos ({div.divisa})</p>
              <p className="kpi-valor positivo">
                {formatearDinero(div.ingresos, div.divisa)}
              </p>
            </div>
            <div className="card">
              <p className="kpi-etiqueta">Gastos ({div.divisa})</p>
              <p className="kpi-valor negativo">
                {formatearDinero(div.gastos, div.divisa)}
              </p>
            </div>
            <div className="card">
              <p className="kpi-etiqueta">Neto ({div.divisa})</p>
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
        </div>
      ))}

      <section className="card">
        <h2>Gastos por categoría</h2>
        {gastosPorCategoria.length === 0 ? (
          <p className="vacio">No hay gastos registrados en el periodo.</p>
        ) : (
          gastosPorCategoria.map((cat) => {
            const pct = Math.max(
              4,
              Math.round((Math.abs(cat.gastos) / maxGastoAbs) * 100)
            );
            return (
              <div
                key={`${cat.categoria}-${cat.divisa}`}
                className="barra-fila"
              >
                <span>
                  {cat.categoria} ({cat.divisa})
                </span>
                <div
                  className="barra-fondo"
                  role="progressbar"
                  aria-label={`${cat.categoria} ${formatearDinero(cat.gastos, cat.divisa)}`}
                  aria-valuenow={pct}
                  aria-valuemin={0}
                  aria-valuemax={100}
                >
                  <div className="barra-relleno" style={{ width: `${pct}%` }} />
                </div>
                <span className="num negativo">
                  {formatearDinero(cat.gastos, cat.divisa)}
                </span>
              </div>
            );
          })
        )}
      </section>

      <section className="card">
        <h2>Desglose por banco</h2>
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
