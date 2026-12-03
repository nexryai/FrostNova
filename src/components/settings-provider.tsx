import * as React from "react";

import { toast } from "sonner";

import { ACCENTS } from "@/lib/accent";
import { api, errorMessage, type Settings } from "@/lib/api";

const DEFAULTS: Settings = {
    favorites: [],
    theme: "system",
    accent: "teal",
    showHidden: false,
    view: "grid",
};

type SettingsState = {
    settings: Settings;
    /** Applies changes, and saves them unless `persist` is false. */
    update: (changes: Partial<Settings>, persist?: boolean) => void;
    resolvedTheme: "light" | "dark";
};

const SettingsContext = React.createContext<SettingsState | undefined>(undefined);

const DARK_QUERY = "(prefers-color-scheme: dark)";

function useSystemTheme() {
    return React.useSyncExternalStore(
        (notify) => {
            const query = window.matchMedia(DARK_QUERY);
            query.addEventListener("change", notify);
            return () => query.removeEventListener("change", notify);
        },
        () => (window.matchMedia(DARK_QUERY).matches ? "dark" : "light"),
    );
}

export function SettingsProvider({ children }: { children: React.ReactNode }) {
    const [settings, setSettings] = React.useState<Settings>(DEFAULTS);
    const [loaded, setLoaded] = React.useState(false);
    const systemTheme = useSystemTheme();
    const resolvedTheme = settings.theme === "system" ? systemTheme : settings.theme;

    React.useEffect(() => {
        api.loadSettings()
            .then(setSettings)
            .catch((error) => toast.error(errorMessage(error)))
            .finally(() => setLoaded(true));
    }, []);

    React.useLayoutEffect(() => {
        const root = document.documentElement;
        root.classList.remove("light", "dark");
        root.classList.add(resolvedTheme);
        const accent = ACCENTS[settings.accent] ?? ACCENTS[DEFAULTS.accent];
        root.style.setProperty("--brand", accent[resolvedTheme]);
    }, [resolvedTheme, settings.accent]);

    const latest = React.useRef(settings);
    React.useEffect(() => {
        latest.current = settings;
    }, [settings]);

    const update = React.useCallback((changes: Partial<Settings>, persist = true) => {
        const next = { ...latest.current, ...changes };
        latest.current = next;
        setSettings(next);
        if (persist) {
            api.saveSettings(next).catch((error) => toast.error(errorMessage(error)));
        }
    }, []);

    const value = React.useMemo(() => ({ settings, update, resolvedTheme }), [settings, update, resolvedTheme]);

    return <SettingsContext.Provider value={value}>{loaded ? children : null}</SettingsContext.Provider>;
}

export function useSettings() {
    const context = React.useContext(SettingsContext);
    if (!context) {
        throw new Error("useSettings must be used within a SettingsProvider");
    }
    return context;
}
