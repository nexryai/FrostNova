import { type ReactNode, useEffect, useState } from "react";

import { IconArrowLeft, IconChevronLeft, IconChevronRight, IconLoader2, IconPhotoOff, IconTrash } from "@tabler/icons-react";

import { Button } from "@/components/ui/button";
import { Empty, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle } from "@/components/ui/empty";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { type Entry, errorMessage, photoUrl } from "@/lib/api";

interface PhotoViewerProps {
    entry: Entry;
    position: number;
    count: number;
    onClose: () => void;
    onStep: (delta: number) => void;
    onTrash: () => void;
}

type Photo = { state: "loading"; url?: string } | { state: "ready"; url: string; width: number; height: number } | { state: "failed"; error: string };

function HeaderButton({ label, onClick, disabled, children }: { label: string; onClick: () => void; disabled?: boolean; children: ReactNode }) {
    return (
        <Tooltip>
            <TooltipTrigger render={<Button variant="ghost" size="icon" aria-label={label} disabled={disabled} onClick={onClick} />}>{children}</TooltipTrigger>
            <TooltipContent>{label}</TooltipContent>
        </Tooltip>
    );
}

export default function PhotoViewer({ entry, position, count, onClose, onStep, onTrash }: PhotoViewerProps) {
    const [photo, setPhoto] = useState<Photo>({ state: "loading" });
    const [loaded, setLoaded] = useState(entry.path);

    if (loaded !== entry.path) {
        setLoaded(entry.path);
        setPhoto({ state: "loading" });
    }

    useEffect(() => {
        let cancelled = false;
        photoUrl(entry.path)
            .then((url) => {
                if (!cancelled) setPhoto({ state: "loading", url });
            })
            .catch((error) => {
                if (!cancelled) setPhoto({ state: "failed", error: errorMessage(error) });
            });
        return () => {
            cancelled = true;
        };
    }, [entry.path]);

    const url = photo.state === "failed" ? undefined : photo.url;

    useEffect(() => {
        const handleKey = (event: KeyboardEvent) => {
            if (event.ctrlKey || event.altKey || event.metaKey) return;
            if (event.key === "ArrowLeft") onStep(-1);
            else if (event.key === "ArrowRight") onStep(1);
        };
        window.addEventListener("keydown", handleKey);
        return () => window.removeEventListener("keydown", handleKey);
    }, [onStep]);

    return (
        <div className="flex h-full flex-col bg-background">
            <header data-tauri-drag-region className="flex h-12 shrink-0 items-center gap-1 border-b px-2">
                <HeaderButton label="Back to files" onClick={onClose}>
                    <IconArrowLeft />
                </HeaderButton>
                <div data-tauri-drag-region className="min-w-0 flex-1 truncate px-2 text-center font-medium">
                    {entry.name}
                </div>
                {photo.state === "ready" && (
                    <span className="px-2 text-xs text-muted-foreground tabular-nums">
                        {photo.width} × {photo.height}
                    </span>
                )}
                <span className="px-2 text-xs text-muted-foreground tabular-nums">
                    {position + 1} / {count}
                </span>
                <HeaderButton label="Previous photo" disabled={position <= 0} onClick={() => onStep(-1)}>
                    <IconChevronLeft />
                </HeaderButton>
                <HeaderButton label="Next photo" disabled={position >= count - 1} onClick={() => onStep(1)}>
                    <IconChevronRight />
                </HeaderButton>
                <HeaderButton label="Move to Trash" disabled={!entry.canTrash} onClick={onTrash}>
                    <IconTrash />
                </HeaderButton>
            </header>
            <div className="relative flex min-h-0 flex-1 items-center justify-center p-4">
                {url && (
                    <img
                        key={url}
                        src={url}
                        alt={entry.name}
                        draggable={false}
                        onLoad={(event) => {
                            const image = event.currentTarget;
                            setPhoto({
                                state: "ready",
                                url: image.src,
                                width: image.naturalWidth,
                                height: image.naturalHeight,
                            });
                        }}
                        onError={() =>
                            setPhoto({
                                state: "failed",
                                error: "This image format is not supported",
                            })
                        }
                        className={photo.state === "ready" ? "max-h-full max-w-full rounded-lg object-contain shadow-lg" : "hidden"}
                    />
                )}
                {photo.state === "loading" && <IconLoader2 className="size-6 animate-spin text-muted-foreground" />}
                {photo.state === "failed" && (
                    <Empty>
                        <EmptyHeader>
                            <EmptyMedia variant="icon">
                                <IconPhotoOff />
                            </EmptyMedia>
                            <EmptyTitle>No preview is available</EmptyTitle>
                            <EmptyDescription>{photo.error}</EmptyDescription>
                        </EmptyHeader>
                    </Empty>
                )}
            </div>
        </div>
    );
}
