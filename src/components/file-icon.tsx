import {
    type Icon,
    IconDeviceDesktop,
    IconDownload,
    IconFile,
    IconFileCode,
    IconFileDescription,
    IconFileSpreadsheet,
    IconFileText,
    IconFileTypePdf,
    IconFileZip,
    IconFolder,
    IconFolderDown,
    IconFolderShare,
    IconFolderSymlink,
    IconHome,
    IconMovie,
    IconMusic,
    IconPhoto,
    IconServer,
    IconTemplate,
} from "@tabler/icons-react";

import type { Entry } from "@/lib/api";
import { cn } from "@/lib/utils";

const CODE = /^(text\/(x-|javascript|css|html|xml)|application\/(json|xml|javascript|x-sh|toml|x-yaml))/;

function iconFor(entry: Entry): { icon: Icon; tone: string } {
    if (entry.directory) {
        return {
            icon: (entry.placeIcon === "downloads" ? IconFolderDown : PLACE_ICONS[entry.placeIcon ?? ""]) ?? (entry.symlink ? IconFolderSymlink : IconFolder),
            tone: "text-brand",
        };
    }
    switch (entry.kind) {
        case "photo":
            return { icon: IconPhoto, tone: "text-emerald-600 dark:text-emerald-400" };
        case "video":
            return { icon: IconMovie, tone: "text-rose-500 dark:text-rose-400" };
        case "audio":
            return { icon: IconMusic, tone: "text-violet-500 dark:text-violet-400" };
        case "archive":
            return { icon: IconFileZip, tone: "text-amber-600 dark:text-amber-400" };
    }
    const mime = entry.mime;
    if (mime.startsWith("image/")) return { icon: IconPhoto, tone: "text-muted-foreground" };
    if (mime.startsWith("video/")) return { icon: IconMovie, tone: "text-muted-foreground" };
    if (mime.startsWith("audio/")) return { icon: IconMusic, tone: "text-muted-foreground" };
    if (mime === "application/pdf") return { icon: IconFileTypePdf, tone: "text-red-500" };
    if (/spreadsheet|excel|csv/.test(mime)) {
        return {
            icon: IconFileSpreadsheet,
            tone: "text-green-600 dark:text-green-400",
        };
    }
    if (/word|opendocument\.text|rtf/.test(mime)) {
        return {
            icon: IconFileDescription,
            tone: "text-blue-600 dark:text-blue-400",
        };
    }
    if (CODE.test(mime)) return { icon: IconFileCode, tone: "text-muted-foreground" };
    if (mime.startsWith("text/")) return { icon: IconFileText, tone: "text-muted-foreground" };
    return { icon: IconFile, tone: "text-muted-foreground" };
}

export function FileIcon({ entry, className }: { entry: Entry; className?: string }) {
    const { icon: Glyph, tone } = iconFor(entry);
    return <Glyph className={cn("shrink-0", tone, className)} stroke={1.5} />;
}

const PLACE_ICONS: Record<string, Icon> = {
    home: IconHome,
    desktop: IconDeviceDesktop,
    documents: IconFileText,
    downloads: IconDownload,
    pictures: IconPhoto,
    music: IconMusic,
    videos: IconMovie,
    public: IconFolderShare,
    templates: IconTemplate,
    root: IconServer,
};

export function PlaceIcon({ name }: { name: string }) {
    const Glyph = PLACE_ICONS[name] ?? IconDeviceDesktop;
    return <Glyph />;
}
