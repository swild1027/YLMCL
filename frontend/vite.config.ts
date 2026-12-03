import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

export default defineConfig(({ mode }) => ({
  define: {
    __YLMCL_NATIVE__: JSON.stringify(mode === "native"),
  },
  plugins: [react({ babel: { plugins: ["babel-plugin-react-compiler"] } })],
  clearScreen: false,
  server: { host: "127.0.0.1", port: 1420, strictPort: true, watch: { ignored: ["**/src-tauri/**"] } },
  build: { target: "es2022", sourcemap: false },
}));
