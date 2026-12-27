import { fileURLToPath } from "node:url";

import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";

export default defineConfig({
  plugins: [react(), tailwindcss()],
  // `@/` is the import alias shadcn components are written against.
  resolve: { alias: { "@": fileURLToPath(new URL("./src", import.meta.url)) } },
  // The Electron shell's modules are `.cts`, which Vite does not strip types from by itself.
  oxc: { include: /\.([cm]?ts|[jt]sx)$/ },
  clearScreen: false,
  // `./dev desktop` serves this through the app's own scheme, so the page is told where the
  // dev server's socket is instead of working it out from its address.
  server: {
    port: 1420,
    strictPort: true,
    hmr: { protocol: "ws", host: "localhost", clientPort: 1420 },
    watch: { ignored: ["**/electron/**"] },
  },
  // The bundle is read from disk by the app, never downloaded, so a large main
  // chunk costs little; heavy optional parts (syntax highlighting) are split anyway.
  build: { target: "es2022", outDir: "dist", chunkSizeWarningLimit: 1500 },
  test: { environment: "node", include: ["src/**/*.test.ts", "electron/**/*.test.ts", "scripts/**/*.test.mjs"] },
});
