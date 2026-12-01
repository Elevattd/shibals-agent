/// <reference types="vitest/config" />
import react from '@vitejs/plugin-react';
import { defineConfig } from 'vite';

/** Puerto de la `ui/` en desarrollo (`tauri dev` la carga de acá; la web usa el 5190). */
const UI_PORT = 5191;

/** Vite y Vitest de la ventanita del agente. */
export default defineConfig({
  plugins: [react()],
  server: { port: UI_PORT, strictPort: true },
  build: { target: 'es2022', sourcemap: false },
  test: {
    globals: true,
    environment: 'jsdom',
    setupFiles: ['./src/test/setup.ts'],
    css: false,
    restoreMocks: true,
  },
});
