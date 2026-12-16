import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

export default defineConfig({
  plugins: [react()],
  build: {
    outDir: "dist",
    emptyOutDir: true,
    rolldownOptions: {
      output: {
        codeSplitting: {
          groups: [
            { name: "mui", test: /[\\/]node_modules[\\/](@mui|@emotion)[\\/]/ },
            { name: "markdown", test: /[\\/]node_modules[\\/](marked)[\\/]/ },
          ],
        },
      },
    },
  },
  server: {
    host: "127.0.0.1",
  },
  preview: {
    host: "127.0.0.1",
  },
});
