import { defineConfig } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";
export default defineConfig({
  plugins: [svelte()],
  build: { target: ["chrome107", "edge107", "firefox104", "safari16"] },
  server: { strictPort: true },
  clearScreen: false,
});
