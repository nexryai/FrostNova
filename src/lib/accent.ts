import type { Accent } from "@/lib/api";

/** Accent colors for the light and dark themes (Tailwind 500 and 400). */
export const ACCENTS: Record<Accent, { label: string; light: string; dark: string }> = {
    sky: {
        label: "Sky",
        light: "oklch(0.685 0.169 237.323)",
        dark: "oklch(0.746 0.16 232.661)",
    },
    blue: {
        label: "Blue",
        light: "oklch(0.623 0.214 259.815)",
        dark: "oklch(0.707 0.165 254.624)",
    },
    violet: {
        label: "Violet",
        light: "oklch(0.606 0.25 292.717)",
        dark: "oklch(0.702 0.183 293.541)",
    },
    pink: {
        label: "Pink",
        light: "oklch(0.656 0.241 354.308)",
        dark: "oklch(0.718 0.202 349.761)",
    },
    rose: {
        label: "Rose",
        light: "oklch(0.645 0.246 16.439)",
        dark: "oklch(0.712 0.194 13.428)",
    },
    orange: {
        label: "Orange",
        light: "oklch(0.705 0.213 47.604)",
        dark: "oklch(0.75 0.183 55.934)",
    },
    amber: {
        label: "Amber",
        light: "oklch(0.769 0.188 70.08)",
        dark: "oklch(0.828 0.189 84.429)",
    },
    green: {
        label: "Green",
        light: "oklch(0.723 0.219 149.579)",
        dark: "oklch(0.792 0.209 151.711)",
    },
    teal: {
        label: "Teal",
        light: "oklch(0.704 0.14 182.503)",
        dark: "oklch(0.777 0.152 181.912)",
    },
    slate: {
        label: "Slate",
        light: "oklch(0.554 0.046 257.417)",
        dark: "oklch(0.704 0.04 256.788)",
    },
};
