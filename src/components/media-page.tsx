// The page layout follows twilight-cloud's player page
// (https://github.com/nexryai/twilight-cloud).
import { useEffect, useRef } from "react";

import { IconAlertTriangle, IconCalendarEvent, IconExternalLink, IconFileInfo, IconFolder, IconPlaylist, IconTrashX, IconX } from "@tabler/icons-react";

import AudioPlayer from "@/components/audio-player";
import VideoPlayer from "@/components/video-player";
import { baseName, type Entry } from "@/lib/api";
import { usePlayer } from "@/lib/player";

interface MediaPageProps {
    entry: Entry;
    /** The audio files in the folder, used as the playback queue. */
    tracks: Entry[];
    onSelect: (entry: Entry) => void;
    onClose: () => void;
    onTrash: () => void;
    onOpenWith: () => void;
}

export default function MediaPage({ entry, tracks, onSelect, onClose, onTrash, onOpenWith }: MediaPageProps) {
    const player = usePlayer(entry.path);
    const playerRef = useRef(player);
    playerRef.current = player;
    const failure = player.error;
    const audio = entry.kind === "audio";
    const position = tracks.findIndex((track) => track.path === entry.path);
    const folder = baseName(entry.path.slice(0, entry.path.lastIndexOf("/")) || "/");

    useEffect(() => {
        const handleKey = (event: KeyboardEvent) => {
            const player = playerRef.current;
            if (document.querySelector('[role="alertdialog"][data-open], [role="dialog"][data-open]') || event.ctrlKey || event.altKey || event.metaKey || (event.target instanceof Element && event.target.closest("select"))) return;
            if (event.key === " " || event.key === "k") {
                event.preventDefault();
                void player.toggle();
            } else if (event.key === "ArrowLeft" || event.key === "ArrowRight") {
                event.preventDefault();
                void player.seek(player.time + (event.key === "ArrowLeft" ? -5 : 5));
            } else if (!audio && (event.key === "f" || event.key === "t")) {
                const mode = event.key === "f" ? "fullscreen" : "theater";
                void player.setDisplay(player.display === mode ? "normal" : mode);
            } else if (event.key === "m") {
                void player.control({ type: "mute", value: !player.muted });
            } else if (audio && (event.key === "n" || event.key === "p")) {
                const next = tracks[position + (event.key === "n" ? 1 : -1)];
                if (next) onSelect(next);
            }
        };
        // Esc leaves theater mode and fullscreen before it closes the player.
        const handleEscape = (event: KeyboardEvent) => {
            const player = playerRef.current;
            if (event.key !== "Escape" || player.display === "normal") return;
            event.preventDefault();
            event.stopImmediatePropagation();
            void player.setDisplay("normal");
        };
        window.addEventListener("keydown", handleKey);
        window.addEventListener("keydown", handleEscape, true);
        return () => {
            window.removeEventListener("keydown", handleKey);
            window.removeEventListener("keydown", handleEscape, true);
        };
    }, [audio, onSelect, position, tracks]);

    const header = (
        <div data-tauri-drag-region className="z-20 flex flex-none items-start justify-between p-8 transition-opacity duration-500 ease-in-out">
            {audio ? (
                <div className="pointer-events-none flex min-w-0 items-center gap-4 text-sm text-gray-300 drop-shadow-lg">
                    <p className="flex min-w-0 items-center gap-2">
                        <IconFolder size={16} />
                        <span className="truncate">{folder}</span>
                    </p>
                    {tracks.length > 1 && position >= 0 && (
                        <p className="flex items-center gap-2 tabular-nums">
                            <IconPlaylist size={16} />
                            {position + 1} / {tracks.length}
                        </p>
                    )}
                </div>
            ) : (
                <div className="pointer-events-none flex min-w-0 flex-col gap-2 text-white drop-shadow-lg">
                    <p className="truncate text-2xl">{entry.name}</p>
                    <div className="flex items-center gap-4 text-sm text-gray-300">
                        {entry.modified !== null && (
                            <p className="flex items-center gap-2">
                                <IconCalendarEvent size={16} />
                                {new Date(entry.modified).toDateString()}
                            </p>
                        )}
                        <p className="flex items-center gap-2 font-mono">
                            <IconFileInfo size={18} />
                            {entry.mime.replace(/^(video|audio)\//, "")}
                        </p>
                    </div>
                </div>
            )}
            <div className="flex items-center gap-4">
                {!audio && (
                    <button type="button" title="Open with another player" aria-label="Open with another player" onClick={onOpenWith} className="cursor-pointer rounded-full border border-white/10 bg-black/20 px-6 py-3 text-white hover:bg-white/20">
                        <IconExternalLink size={20} />
                    </button>
                )}
                <div className="flex items-center overflow-hidden rounded-full border border-white/10 bg-black/20 text-white">
                    <button type="button" title="Move to Trash" disabled={!entry.canTrash} onClick={onTrash} className="flex cursor-pointer items-center gap-2 px-6 py-3 transition-colors enabled:hover:bg-white/20 disabled:cursor-default disabled:opacity-50">
                        <IconTrashX size={20} />
                    </button>
                </div>
                <div className="flex items-center overflow-hidden rounded-full border border-white/10 bg-black/20 text-white">
                    <button type="button" title="Back to files" onClick={onClose} className="flex cursor-pointer items-center gap-2 border-l border-white/10 px-6 py-3 transition-colors hover:bg-white/20">
                        <IconX size={20} />
                    </button>
                </div>
            </div>
        </div>
    );

    const failed = failure && (
        <div className="flex h-full w-full flex-col items-center justify-center gap-3 text-gray-300">
            <IconAlertTriangle size={32} />
            <p className="max-w-md text-center text-sm">{failure}</p>
        </div>
    );

    if (audio) {
        // The audio player fills the page so its light reaches behind the header.
        return (
            <div className="fixed inset-0 overflow-hidden bg-black">
                <div className="absolute inset-x-0 top-0 z-20">{header}</div>
                <div className={`absolute inset-0 ${failure ? "pt-24" : ""}`}>{failed || <AudioPlayer player={player} entry={entry} tracks={tracks} onSelect={onSelect} />}</div>
            </div>
        );
    }

    return (
        <div className="mpv-video-page fixed inset-0 flex items-center justify-center overflow-hidden">
            <div className="flex h-full w-full flex-col">
                {player.display !== "fullscreen" && header}
                <div className="relative min-h-0 flex-1">
                    {failed || (
                        <div className="h-full overflow-hidden">
                            <VideoPlayer player={player} />
                        </div>
                    )}
                </div>
            </div>
        </div>
    );
}
