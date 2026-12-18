import { useMemo, useState } from "react";
import { Movimiento, formatearDinero } from "../api";

interface Props {
  movimientos: Movimiento[];
  /** Año a mostrar; `null` = últimos 12 meses con datos. */
  anio?: number | null;
}

interface PuntoMes {
  mes: string; // YYYY-MM
  etiqueta: string; // Ene 26
  ingresos: number; // céntimos >= 0
  gastosAbs: number; // céntimos >= 0
  neto: number; // céntimos
}

const MESES_CORTOS = [
  "Ene",
  "Feb",
  "Mar",
  "Abr",
  "May",
  "Jun",
  "Jul",
  "Ago",
  "Sep",
  "Oct",
  "Nov",
  "Dic",
];

function etiquetarMes(mesIso: string): string {
  const [anio, mes] = mesIso.split("-");
  const idx = Number.parseInt(mes ?? "", 10) - 1;
  const nombre = MESES_CORTOS[idx] ?? mesIso;
  const anioCorto = (anio ?? "").slice(-2);
  return `${nombre} ${anioCorto}`;
}

function formatearEjeCorto(centimos: number, divisa: string): string {
  const euros = Math.round(centimos / 100);
  const simbolo = divisa === "EUR" ? "€" : divisa;
  if (Math.abs(euros) >= 1000) {
    const k = (euros / 1000).toFixed(1).replace(".0", "").replace(".", ",");
    return `${k}k ${simbolo}`;
  }
  return `${euros} ${simbolo}`;
}

export function GraficaMensual({ movimientos, anio = null }: Props) {
  const divisas = useMemo(() => {
    const mapa = new Map<string, number>();
    for (const m of movimientos) {
      if (m.tipo !== "operativo") continue;
      mapa.set(m.divisa, (mapa.get(m.divisa) ?? 0) + 1);
    }
    return [...mapa.entries()]
      .sort((a, b) => b[1] - a[1])
      .map(([div]) => div);
  }, [movimientos]);

  const [divisaSel, setDivisaSel] = useState<string>("");
  const [mesActivo, setMesActivo] = useState<string | null>(null);

  const divisa = divisaSel && divisas.includes(divisaSel) ? divisaSel : (divisas[0] ?? "EUR");

  const puntos = useMemo<PuntoMes[]>(() => {
    const porMes = new Map<string, { ingresos: number; gastosAbs: number }>();
    for (const m of movimientos) {
      if (m.tipo !== "operativo" || m.divisa !== divisa) continue;
      if (anio !== null && !m.fecha.startsWith(`${anio}-`)) continue;
      const mes = m.fecha.slice(0, 7);
      if (mes.length !== 7) continue;
      const actual = porMes.get(mes) ?? { ingresos: 0, gastosAbs: 0 };
      if (m.importe >= 0) {
        actual.ingresos += m.importe;
      } else {
        actual.gastosAbs += Math.abs(m.importe);
      }
      porMes.set(mes, actual);
    }

    return [...porMes.entries()]
      .sort((a, b) => a[0].localeCompare(b[0]))
      .slice(-12)
      .map(([mes, d]) => ({
        mes,
        etiqueta: etiquetarMes(mes),
        ingresos: d.ingresos,
        gastosAbs: d.gastosAbs,
        neto: d.ingresos - d.gastosAbs,
      }));
  }, [movimientos, divisa, anio]);

  if (puntos.length === 0) {
    return null;
  }

  const W = 760;
  const H = 250;
  const padL = 62;
  const padR = 20;
  const padT = 18;
  const padB = 34;
  const innerW = W - padL - padR;
  const innerH = H - padT - padB;

  const maxVal = Math.max(
    100,
    ...puntos.map((p) => Math.max(p.ingresos, p.gastosAbs, Math.max(0, p.neto)))
  );
  // Redondeo limpio hacia arriba al múltiplo más cercano de 500 € (50.000 céntimos) o 100 €
  const paso = maxVal > 200_000 ? 50_000 : 10_000;
  const techo = Math.ceil(maxVal / paso) * paso;

  const yDe = (val: number) =>
    padT + innerH - Math.max(0, Math.min(1, val / techo)) * innerH;

  const slotW = innerW / Math.max(puntos.length, 1);
  const barW = Math.min(26, Math.max(10, slotW * 0.28));
  const gap = Math.max(4, barW * 0.22);

  const ticks = [0, 0.25, 0.5, 0.75, 1].map((f) => Math.round(techo * f));

  const lineaNeto = puntos
    .map((p, i) => {
      const cx = padL + slotW * i + slotW / 2;
      const cy = yDe(Math.max(0, p.neto));
      return `${cx.toFixed(1)},${cy.toFixed(1)}`;
    })
    .join(" ");

  const detalle =
    puntos.find((p) => p.mes === mesActivo) ?? puntos[puntos.length - 1];

  return (
    <section className="card">
      <div className="grafica-header">
        <div>
          <h2 style={{ marginBottom: "0.2rem" }}>
            Evolución mensual ({divisa})
          </h2>
          {detalle && (
            <p className="subtitulo">
              <strong>{detalle.etiqueta}:</strong>{" "}
              <span className="positivo">
                +{formatearDinero(detalle.ingresos, divisa)}
              </span>{" "}
              ·{" "}
              <span className="negativo">
                -{formatearDinero(detalle.gastosAbs, divisa)}
              </span>{" "}
              · Neto:{" "}
              <strong className={detalle.neto >= 0 ? "positivo" : "negativo"}>
                {formatearDinero(detalle.neto, divisa)}
              </strong>
            </p>
          )}
        </div>

        <div style={{ display: "flex", alignItems: "center", gap: "0.9rem", flexWrap: "wrap" }}>
          <div className="grafica-leyenda">
            <span className="leyenda-item">
              <span className="leyenda-punto" style={{ background: "#10b981" }} />
              Ingresos
            </span>
            <span className="leyenda-item">
              <span className="leyenda-punto" style={{ background: "#f43f5e" }} />
              Gastos
            </span>
            <span className="leyenda-item">
              <span className="leyenda-punto" style={{ background: "#818cf8" }} />
              Ahorro neto
            </span>
          </div>

          {divisas.length > 1 && (
            <select
              aria-label="Divisa de la gráfica"
              className="btn-sec"
              value={divisa}
              onChange={(e) => setDivisaSel(e.target.value)}
            >
              {divisas.map((d) => (
                <option key={d} value={d}>
                  {d}
                </option>
              ))}
            </select>
          )}
        </div>
      </div>

      <div className="grafica-wrap">
        <svg
          className="grafica-svg"
          viewBox={`0 0 ${W} ${H}`}
          role="img"
          aria-label={`Gráfica mensual de ingresos, gastos y ahorro neto en ${divisa}`}
        >
          {/* Rejilla horizontal */}
          {ticks.map((t) => {
            const y = yDe(t);
            return (
              <g key={t}>
                <line
                  x1={padL}
                  x2={W - padR}
                  y1={y}
                  y2={y}
                  className="grafica-grid"
                />
                <text
                  x={padL - 8}
                  y={y + 4}
                  textAnchor="end"
                  className="grafica-eje-txt"
                >
                  {formatearEjeCorto(t, divisa)}
                </text>
              </g>
            );
          })}

          {/* Barras agrupadas por mes */}
          {puntos.map((p, i) => {
            const cx = padL + slotW * i + slotW / 2;
            const xIng = cx - barW - gap / 2;
            const xGas = cx + gap / 2;
            const yIng = yDe(p.ingresos);
            const yGas = yDe(p.gastosAbs);
            const hIng = Math.max(2, padT + innerH - yIng);
            const hGas = Math.max(2, padT + innerH - yGas);

            return (
              <g
                key={p.mes}
                onMouseEnter={() => setMesActivo(p.mes)}
                onMouseLeave={() => setMesActivo(null)}
                style={{ cursor: "pointer" }}
              >
                <rect
                  x={xIng}
                  y={p.ingresos > 0 ? yIng : padT + innerH - 2}
                  width={barW}
                  height={p.ingresos > 0 ? hIng : 2}
                  rx={5}
                  fill="#10b981"
                  className="grafica-barra"
                >
                  <title>{`${p.etiqueta} · Ingresos: ${formatearDinero(p.ingresos, divisa)}`}</title>
                </rect>

                <rect
                  x={xGas}
                  y={p.gastosAbs > 0 ? yGas : padT + innerH - 2}
                  width={barW}
                  height={p.gastosAbs > 0 ? hGas : 2}
                  rx={5}
                  fill="#f43f5e"
                  className="grafica-barra"
                >
                  <title>{`${p.etiqueta} · Gastos: -${formatearDinero(p.gastosAbs, divisa)}`}</title>
                </rect>

                <text
                  x={cx}
                  y={H - 10}
                  textAnchor="middle"
                  className="grafica-eje-txt"
                  fontWeight={detalle?.mes === p.mes ? "700" : "400"}
                >
                  {p.etiqueta}
                </text>
              </g>
            );
          })}

          {/* Línea de ahorro neto (si hay al menos 2 meses) */}
          {puntos.length >= 2 && (
            <polyline
              fill="none"
              stroke="#818cf8"
              strokeWidth="2.5"
              strokeLinejoin="round"
              strokeLinecap="round"
              points={lineaNeto}
            />
          )}

          {/* Puntos sobre la línea de ahorro neto */}
          {puntos.map((p, i) => {
            const cx = padL + slotW * i + slotW / 2;
            const cy = yDe(Math.max(0, p.neto));
            return (
              <circle
                key={`dot-${p.mes}`}
                cx={cx}
                cy={cy}
                r={detalle?.mes === p.mes ? 5.5 : 4}
                fill="#818cf8"
                stroke="var(--surface)"
                strokeWidth="2"
              >
                <title>{`${p.etiqueta} · Ahorro neto: ${formatearDinero(p.neto, divisa)}`}</title>
              </circle>
            );
          })}
        </svg>
      </div>
    </section>
  );
}
