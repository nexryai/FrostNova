import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

import { resolve } from "node:path";

// https://vite.dev/config/
export default defineConfig({
    plugins: [react(), tailwindcss()],
    resolve: {
        alias: {
            "@": resolve(import.meta.dirname, "./src"),
        },
    },
    // Tauri loads the development server from this fixed address.
    clearScreen: false,
    server: {
        port: 1420,
        strictPort: true,
        host: "localhost",
    },
    build: {
        // WebKitGTK is the only engine that runs the interface.
        target: "safari16",
    },
});
