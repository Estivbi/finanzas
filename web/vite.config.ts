import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

// Proxy local hacia el servidor Rust en desarrollo para evitar abrir CORS.
const proxyApi = {
  target: "http://127.0.0.1:3000",
  changeOrigin: false,
};

export default defineConfig({
  plugins: [react()],
  server: {
    host: "127.0.0.1",
    port: 5173,
    proxy: {
      "/importar": proxyApi,
      "/movimientos": proxyApi,
      "/resumen": proxyApi,
      "/reglas": proxyApi,
      "/recurrentes": proxyApi,
      "/metas": proxyApi,
      "/sugerencias": proxyApi,
      "/asistente": proxyApi,
    },
  },
  build: {
    outDir: "dist",
    emptyOutDir: true,
  },
});
