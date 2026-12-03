import type { Entry } from "@/lib/api";

export function downloadGroups(entries: Entry[], now = new Date()) {
    const today = new Date(now.getFullYear(), now.getMonth(), now.getDate());
    const daysAgo = (days: number) => new Date(today.getFullYear(), today.getMonth(), today.getDate() - days).getTime();
    const mondayOffset = (today.getDay() + 6) % 7;
    const sections = [
        ["Today", today.getTime()],
        ["Yesterday", daysAgo(1)],
        ["Earlier this week", daysAgo(mondayOffset)],
        ["Last week", daysAgo(mondayOffset + 7)],
        ["Earlier this month", new Date(today.getFullYear(), today.getMonth(), 1).getTime()],
        ["Last month", new Date(today.getFullYear(), today.getMonth() - 1, 1).getTime()],
        ["Older", -Infinity],
    ] as const;
    const sorted = [...entries].sort((a, b) => (b.added ?? -1) - (a.added ?? -1));
    const headings = new Map<number, string>();
    let previous: string | undefined;
    for (const [index, entry] of sorted.entries()) {
        const added = entry.added;
        const label = added === null ? "Unknown date" : sections.find(([, start]) => added >= start)?.[0];
        if (label !== undefined && label !== previous) headings.set(index, label);
        previous = label;
    }
    return { entries: sorted, headings };
}
