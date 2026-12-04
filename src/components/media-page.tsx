// The page layout follows twilight-cloud's player page
// (https://github.com/nexryai/twilight-cloud).
import { useEffect, useRef, useState } from "react";

import { IconAlertTriangle, IconCalendarEvent, IconExternalLink, IconFileInfo, IconFolder, IconPlaylist, IconTrashX, IconX } from "@tabler/icons-react";

import AudioPlayer from "@/components/audio-player";
import VideoPlayer from "@/components/video-player";
import { api, baseName, type Entry, errorMessage, formatSize, mediaUrl } from "@/lib/api";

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
    const [error, setError] = useState<{ path: string; message: string } | null>(null);
    const mediaRef = useRef<HTMLMediaElement | null>(null);
    const [withoutSubtitles, setWithoutSubtitles] = useState(false);
    const [copyPath, setCopyPath] = useState<string | null>(null);
    const [copyBytes, setCopyBytes] = useState(0);
    const [copyError, setCopyError] = useState<string | null>(null);
    const url = mediaUrl(copyPath ?? entry.path);
    const failure = error?.path === entry.path ? error.message : null;
    const audio = entry.kind === "audio";
    const position = tracks.findIndex((track) => track.path === entry.path);
    const folder = baseName(entry.path.slice(0, entry.path.lastIndexOf("/")) || "/");

    useEffect(() => {
        if (!withoutSubtitles) return;
        let active = true;
        let job: string | undefined;
        let timer: ReturnType<typeof setTimeout>;
        const release = () => {
            if (job) void api.closePlaybackCopy(job).catch(() => {});
            job = undefined;
        };
        const check = async (id: string) => {
            try {
                const status = await api.playbackCopyStatus(id);
                if (!active) return;
                setCopyBytes(status.bytes);
                if (status.path) setCopyPath(status.path);
                else timer = setTimeout(() => void check(id), 500);
            } catch (error) {
                release();
                if (active) setCopyError(errorMessage(error));
            }
        };
        setCopyBytes(0);
        setCopyError(null);
        void api.startPlaybackCopy(entry.path).then(
            (id) => {
                job = id;
                if (active) void check(id);
                else release();
            },
            (error) => {
                if (active) setCopyError(errorMessage(error));
            },
        );
        return () => {
            active = false;
            clearTimeout(timer);
            release();
        };
    }, [entry.path, withoutSubtitles]);

    useEffect(() => {
        const handleKey = (event: KeyboardEvent) => {
            const media = mediaRef.current;
            if (!media || event.ctrlKey || event.altKey || event.metaKey || (event.target instanceof Element && event.target.closest("select"))) return;
            if (event.key === " " || event.key === "k") {
                event.preventDefault();
                if (media.paused) void media.play();
                else media.pause();
            } else if (event.key === "ArrowLeft" || event.key === "ArrowRight") {
                event.preventDefault();
                media.currentTime += event.key === "ArrowLeft" ? -5 : 5;
            } else if (event.key === "m") {
                media.muted = !media.muted;
            } else if (audio && (event.key === "n" || event.key === "p")) {
                const next = tracks[position + (event.key === "n" ? 1 : -1)];
                if (next) onSelect(next);
            }
        };
        window.addEventListener("keydown", handleKey);
        return () => window.removeEventListener("keydown", handleKey);
    }, [audio, onSelect, position, tracks]);

    const reportError = () => {
        const detail = mediaRef.current?.error?.message;
        setError({
            path: entry.path,
            message: `This file cannot be played. Install the GStreamer plugins for its format.${detail ? ` (${detail})` : ""}`,
        });
    };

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
                    <button type="button" title="Move to Trash" onClick={onTrash} className="flex cursor-pointer items-center gap-2 px-6 py-3 transition-colors hover:bg-white/20">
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
                <div className={`absolute inset-0 ${failure ? "pt-24" : ""}`}>{failed || <AudioPlayer ref={mediaRef} src={url} entry={entry} tracks={tracks} onSelect={onSelect} onError={reportError} />}</div>
            </div>
        );
    }

    return (
        <div className="fixed inset-0 flex items-center justify-center overflow-hidden bg-black">
            <div className="flex h-full w-full flex-col">
                {header}
                <div className="relative min-h-0 flex-1">
                    {failed || (
                        <div className="h-full overflow-hidden">
                            {withoutSubtitles && !copyPath ? (
                                <div className="flex h-full flex-col items-center justify-center gap-3 px-4 text-center text-sm text-white">
                                    <p role="status">{copyError || `Preparing subtitle-free playback… ${formatSize(copyBytes)} written`}</p>
                                    <button type="button" className="underline" onClick={() => setWithoutSubtitles(false)}>
                                        {copyError ? "Back to original" : "Cancel"}
                                    </button>
                                </div>
                            ) : (
                                <VideoPlayer key={url} ref={mediaRef} src={url} path={entry.path} onOpenWith={onOpenWith} onIgnoreSubtitles={!copyPath && entry.path.toLowerCase().endsWith(".mkv") ? () => setWithoutSubtitles(true) : undefined} />
                            )}
                        </div>
                    )}
                </div>
            </div>
        </div>
    );
}
