import { defineConfig } from "vite";
import vue from "@vitejs/plugin-vue";
import tailwindcss from "@tailwindcss/vite";
import path from "node:path";

export default defineConfig({
  plugins: [vue(), tailwindcss()],
  resolve: {
    alias: {
      "@": path.resolve(__dirname, "./src"),
    },
  },
  clearScreen: false,
  server: {
    host: "127.0.0.1",
    port: 1420,
    strictPort: true,
    watch: {
      ignored: ["**/src-tauri/**", "**/crates/**", "**/target/**"],
    },
  },
  build: {
    target: "esnext",
    sourcemap: false,
    chunkSizeWarningLimit: 2000,
    rollupOptions: {
      output: {
        manualChunks(id) {
          if (id.includes("node_modules/mermaid") || id.includes("cytoscape")) {
            return "vendor-mermaid";
          }
          if (id.includes("node_modules/shiki")) {
            return "vendor-shiki";
          }
          if (id.includes("node_modules/@codemirror") || id.includes("node_modules/codemirror")) {
            return "vendor-codemirror";
          }
          if (id.includes("node_modules/@xterm")) {
            return "vendor-xterm";
          }
          if (id.includes("node_modules/katex")) {
            return "vendor-katex";
          }
        },
      },
    },
  },
});
