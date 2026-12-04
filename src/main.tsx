import { StrictMode } from "react";

import { createRoot } from "react-dom/client";

import "@/index.css";

import App from "@/App";
import { PolkitDialog } from "@/components/polkit-dialog";
import { SettingsProvider } from "@/components/settings-provider";
import { Toaster } from "@/components/ui/sonner";
import { TooltipProvider } from "@/components/ui/tooltip";

// Replace the webview's own menu, which offers reload and navigation.
document.addEventListener("contextmenu", (event) => {
    const target = event.target as Element | null;
    if (!target?.closest("input, textarea, [contenteditable='true']")) {
        event.preventDefault();
    }
});

const root = document.getElementById("root");
if (!root) throw new Error("Missing FrostNova root element");

createRoot(root).render(
    <StrictMode>
        <SettingsProvider>
            <TooltipProvider delay={400}>
                <App />
                <PolkitDialog />
                <Toaster position="bottom-right" />
            </TooltipProvider>
        </SettingsProvider>
    </StrictMode>,
);
