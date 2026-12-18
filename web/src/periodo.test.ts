import assert from "node:assert/strict";
import { test } from "node:test";
import {
  aniosDisponibles,
  etiquetaPeriodo,
  periodoPorDefecto,
  rangoDePeriodo,
  rangoDeFechas,
} from "./periodo.ts";

test("rango de un año completo", () => {
  assert.deepEqual(rangoDePeriodo({ anio: 2026, mes: null }), {
    desde: "2026-01-01",
    hasta: "2026-12-31",
  });
});

test("rango de un mes respeta los días de cada mes y los bisiestos", () => {
  assert.deepEqual(rangoDePeriodo({ anio: 2026, mes: 12 }), {
    desde: "2026-12-01",
    hasta: "2026-12-31",
  });
  assert.deepEqual(rangoDePeriodo({ anio: 2026, mes: 2 }), {
    desde: "2026-02-01",
    hasta: "2026-02-28",
  });
  assert.deepEqual(rangoDePeriodo({ anio: 2028, mes: 2 }), {
    desde: "2028-02-01",
    hasta: "2028-02-29",
  });
});

test("'todo' no limita fechas", () => {
  assert.equal(rangoDePeriodo({ anio: null, mes: null }), undefined);
});

test("años disponibles: únicos, del más reciente al más antiguo, ignorando fechas rotas", () => {
  assert.deepEqual(
    aniosDisponibles(["2026-03-01", "2025-12-31", "2026-12-01", "basura", ""]),
    [2026, 2025]
  );
  assert.deepEqual(aniosDisponibles([]), []);
});

test("rango de fechas de los datos", () => {
  assert.deepEqual(rangoDeFechas(["2026-03-01", "2025-10-05", "2026-12-18"]), {
    min: "2025-10-05",
    max: "2026-12-18",
  });
  assert.equal(rangoDeFechas([]), undefined);
});

test("por defecto: el año en curso si tiene datos", () => {
  assert.deepEqual(periodoPorDefecto(2026, [2026, 2025]), {
    anio: 2026,
    mes: null,
  });
});

test("por defecto: si el año en curso aún no tiene datos, el último con datos", () => {
  // Principios de 2027, antes de importar nada nuevo: no mostrar una pantalla vacía.
  assert.deepEqual(periodoPorDefecto(2027, [2026, 2025]), {
    anio: 2026,
    mes: null,
  });
});

test("por defecto: sin datos, todo", () => {
  assert.deepEqual(periodoPorDefecto(2026, []), { anio: null, mes: null });
});

test("etiquetas de periodo", () => {
  assert.equal(etiquetaPeriodo({ anio: 2026, mes: 12 }), "dic 2026");
  assert.equal(etiquetaPeriodo({ anio: 2026, mes: null }), "2026");
  assert.equal(
    etiquetaPeriodo(
      { anio: null, mes: null },
      { min: "2025-10-05", max: "2026-12-18" }
    ),
    "todo el histórico (oct 2025 – dic 2026)"
  );
  assert.equal(
    etiquetaPeriodo({ anio: null, mes: null }),
    "todo el histórico"
  );
});
