// Twilight-cloud controls over the native libmpv rendering surface.
import type React from "react";
import { useEffect, useRef, useState } from "react";

import { IconBrandSpeedtest, IconLanguage, IconListDetails, IconMaximize, IconMinimize, IconPictureInPicture, IconPlayerPause, IconPlayerPlay, IconSettings, IconViewportNarrow, IconViewportWide, IconVolume, IconVolumeOff } from "@tabler/icons-react";

import { DropdownMenu, DropdownMenuContent, DropdownMenuRadioGroup, DropdownMenuRadioItem, DropdownMenuShortcut, DropdownMenuSub, DropdownMenuSubContent, DropdownMenuSubTrigger, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import { formatTime, type Player } from "@/lib/player";

export default function VideoPlayer({ player }: { player: Player }) {
    const { time: currentTime, duration, muted: isMuted, speed: playbackRate } = player;
    const volume = player.volume / 100;
    const isPlaying = !player.paused && !player.ended;
    const tracks = player.details?.tracks ?? [];
    const chapters = player.details?.chapters ?? [];
    const [showSpeedMenu, setShowSpeedMenu] = useState(false);
    const [showControls, setShowControls] = useState(true);
    const [compact, setCompact] = useState(false);
    const controlsTimeoutRef = useRef<ReturnType<typeof setTimeout> | null>(null);
    const boxRef = useRef<HTMLDivElement>(null);
    const playerRef = useRef(player);
    playerRef.current = player;

    // mpv draws below the webview, so tell it where the video element used to be.
    useEffect(() => {
        const box = boxRef.current;
        if (!box) return;
        const report = () => {
            const rect = box.getBoundingClientRect();
            const width = window.innerWidth;
            const height = window.innerHeight;
            if (!width || !height || !rect.width || !rect.height) return;
            const ratio = (value: number) => Math.min(0.99, Math.max(0, value));
            void playerRef.current.setViewport([ratio(rect.left / width), ratio(rect.top / height), ratio((width - rect.right) / width), ratio((height - rect.bottom) / height)]);
        };
        const observer = new ResizeObserver(report);
        observer.observe(box);
        window.addEventListener("resize", report);
        report();
        return () => {
            observer.disconnect();
            window.removeEventListener("resize", report);
        };
    }, []);
    useEffect(
        () => () => {
            if (controlsTimeoutRef.current) clearTimeout(controlsTimeoutRef.current);
        },
        [],
    );
    const togglePlay = () => void player.toggle();
    const toggleMute = () => void player.control({ type: "mute", value: !isMuted });
    const fraction = (e: React.MouseEvent<HTMLDivElement>) => {
        const rect = e.currentTarget.getBoundingClientRect();
        return Math.max(0, Math.min(1, (e.clientX - rect.left) / rect.width));
    };
    const handleSeek = (e: React.MouseEvent<HTMLDivElement>) => void player.seek(fraction(e) * duration);
    const handleVolumeChange = (e: React.MouseEvent<HTMLDivElement>) => {
        void player.control({ type: "volume", value: fraction(e) * 100 });
        if (isMuted) toggleMute();
    };
    const changePlaybackRate = (speed: number) => void player.control({ type: "speed", value: speed });
    const togglePiP = () => {
        // The native side leaves theater and fullscreen modes first.
        if (!compact) player.setDisplay("normal");
        void player.control({ type: "compact", value: !compact });
        setCompact(!compact);
    };
    const toggleDisplay = (mode: "theater" | "fullscreen") => {
        if (compact) setCompact(false);
        void player.setDisplay(player.display === mode ? "normal" : mode);
    };
    const handleMouseMove = () => {
        setShowControls(true);
        if (controlsTimeoutRef.current) {
            clearTimeout(controlsTimeoutRef.current);
        }
        controlsTimeoutRef.current = setTimeout(() => {
            if (isPlaying) setShowControls(false);
        }, 1000);
    };

    const handleMouseLeave = () => {
        if (controlsTimeoutRef.current) {
            clearTimeout(controlsTimeoutRef.current);
        }
        if (isPlaying) {
            controlsTimeoutRef.current = setTimeout(() => {
                setShowControls(false);
            }, 1000);
        }
    };

    const speedOptions = [0.5, 0.75, 1, 1.25, 1.5, 2];
    const [hover, setHover] = useState<number | null>(null);
    /** The chapter playing at `time`: the last one that starts at or before it. */
    const chapterAt = (time: number) => chapters.findLast((chapter) => chapter.start <= time);
    const chapterTitle = (chapter: (typeof chapters)[number]) => chapter.title || `Chapter ${chapters.indexOf(chapter) + 1}`;
    const currentChapter = chapterAt(currentTime);
    const hoverChapter = hover === null ? undefined : chapterAt(hover * duration);
    const seekChapter = (chapter: (typeof chapters)[number]) => {
        void player.seek(chapter.start);
        if (player.ended) void player.control({ type: "pause", value: false });
    };
    const percent = (time: number) => `${duration > 0 ? (time / duration) * 100 : 0}%`;

    return (
        <div className="h-full w-full" onMouseMove={handleMouseMove} onMouseLeave={handleMouseLeave}>
            <div className={player.display === "fullscreen" ? "h-full w-full" : "mx-auto aspect-video h-full max-w-full pb-8"}>
                <div ref={boxRef} className="h-full w-full" />
            </div>
            <button type="button" className="absolute inset-0" aria-label={isPlaying ? "Pause video" : "Play video"} onClick={togglePlay} />
            {/* Custom Controls */}
            <div className={`fixed right-0 bottom-0 left-0 z-20 bg-linear-to-t from-black/90 via-black/60 to-transparent p-4 transition-opacity duration-300 ${!isPlaying || showControls || showSpeedMenu ? "opacity-100" : "opacity-0"}`}>
                {/* Progress Bar */}
                <div className="mb-4">
                    <div className="group/progress relative h-1.5 cursor-pointer rounded-full bg-white/20" onClick={handleSeek} onMouseMove={(event) => setHover(fraction(event))} onMouseLeave={() => setHover(null)}>
                        {/* Progress */}
                        <div className="absolute h-full rounded-full bg-white" style={{ width: percent(currentTime) }} />
                        {/* Chapters: a notch at the start of each, which seeks to it */}
                        {duration > 0 &&
                            chapters
                                .filter((chapter) => chapter.start > 0 && chapter.start < duration)
                                .map((chapter) => (
                                    <button
                                        type="button"
                                        key={`${chapter.start}-${chapter.title}`}
                                        aria-label={`Go to ${chapterTitle(chapter)}`}
                                        onClick={(event) => {
                                            event.stopPropagation();
                                            seekChapter(chapter);
                                        }}
                                        className="absolute top-1/2 flex h-4 w-2 -translate-x-1/2 -translate-y-1/2 cursor-pointer justify-center"
                                        style={{ left: percent(chapter.start) }}
                                    >
                                        <span className="my-auto block h-1.5 w-0.5 bg-black/70" />
                                    </button>
                                ))}
                        {/* Thumb */}
                        <div
                            className="pointer-events-none absolute top-1/2 h-3 w-3 -translate-y-1/2 rounded-full bg-white opacity-0 shadow-lg transition-opacity group-hover/progress:opacity-100"
                            style={{
                                left: percent(currentTime),
                                marginLeft: "-6px",
                            }}
                        />
                        {/* The time, and chapter, under the pointer */}
                        {hover !== null && duration > 0 && (
                            <div className="pointer-events-none absolute bottom-full mb-3 -translate-x-1/2 rounded-lg bg-gray-800/50 px-3 py-1.5 text-center text-xs whitespace-nowrap text-white shadow-xl backdrop-blur-sm" style={{ left: `${Math.min(Math.max(hover * 100, 6), 94)}%` }}>
                                {hoverChapter && <p className="max-w-56 truncate font-medium">{chapterTitle(hoverChapter)}</p>}
                                <p className="text-gray-200 tabular-nums">{formatTime(hover * duration)}</p>
                            </div>
                        )}
                    </div>
                </div>

                <div className="flex items-center justify-between">
                    {/* Left Controls */}
                    <div className="flex items-center gap-3">
                        <button type="button" onClick={togglePlay} className="flex h-10 w-10 items-center justify-center rounded-full bg-white/10 transition-colors hover:bg-white/20">
                            {isPlaying ? <IconPlayerPause size={20} className="text-white" /> : <IconPlayerPlay size={20} className="text-white" />}
                        </button>

                        {/* Volume */}
                        <div className="group/volume flex items-center gap-2">
                            <button type="button" onClick={toggleMute} className="flex h-8 w-8 items-center justify-center rounded-full transition-colors hover:bg-white/10">
                                {isMuted || volume === 0 ? <IconVolumeOff size={18} className="text-white" /> : <IconVolume size={18} className="text-white" />}
                            </button>
                            <div className="w-0 overflow-hidden transition-all duration-300 group-hover/volume:w-20">
                                <div className="relative h-1 cursor-pointer rounded-full bg-white/20" onClick={handleVolumeChange}>
                                    <div className="absolute h-full rounded-full bg-white" style={{ width: `${isMuted ? 0 : volume * 100}%` }} />
                                </div>
                            </div>
                        </div>

                        {/* Time */}
                        <span className="text-sm font-medium text-white">
                            {formatTime(currentTime)} / {formatTime(duration)}
                        </span>
                    </div>

                    {/* Right Controls */}
                    <div className="flex items-center gap-2">
                        {/* Playback settings */}
                        <DropdownMenu open={showSpeedMenu} onOpenChange={setShowSpeedMenu}>
                            <DropdownMenuTrigger render={<button type="button" aria-label="Playback settings" className="flex h-8 w-8 items-center justify-center rounded-full transition-colors hover:bg-white/10" />}>
                                <IconSettings size={18} className="text-white" />
                            </DropdownMenuTrigger>
                            <DropdownMenuContent side="top" align="end" sideOffset={8} className="w-60">
                                {tracks.length > 1 && (
                                    <DropdownMenuSub>
                                        <DropdownMenuSubTrigger>
                                            <IconLanguage />
                                            Audio Track
                                            <DropdownMenuShortcut className="max-w-24 truncate tracking-normal">{tracks.find((track) => track.id === player.aid)?.name}</DropdownMenuShortcut>
                                        </DropdownMenuSubTrigger>
                                        <DropdownMenuSubContent className="max-h-[60vh] w-64">
                                            <DropdownMenuRadioGroup value={String(player.aid)} onValueChange={(value) => void player.control({ type: "audio", value: Number(value) })}>
                                                {tracks.map((track, index) => (
                                                    <DropdownMenuRadioItem key={track.id} value={String(track.id)}>
                                                        <span className="truncate">
                                                            {index + 1}. {track.name}
                                                        </span>
                                                    </DropdownMenuRadioItem>
                                                ))}
                                            </DropdownMenuRadioGroup>
                                        </DropdownMenuSubContent>
                                    </DropdownMenuSub>
                                )}
                                {chapters.length > 0 && (
                                    <DropdownMenuSub>
                                        <DropdownMenuSubTrigger>
                                            <IconListDetails />
                                            Chapters
                                            <DropdownMenuShortcut className="max-w-24 truncate tracking-normal">{currentChapter && chapterTitle(currentChapter)}</DropdownMenuShortcut>
                                        </DropdownMenuSubTrigger>
                                        <DropdownMenuSubContent className="max-h-[60vh] w-72">
                                            <DropdownMenuRadioGroup
                                                value={currentChapter ? String(chapters.indexOf(currentChapter)) : ""}
                                                onValueChange={(value) => {
                                                    const chapter = chapters[Number(value)];
                                                    if (chapter) seekChapter(chapter);
                                                }}
                                            >
                                                {chapters.map((chapter, index) => (
                                                    <DropdownMenuRadioItem key={`${chapter.start}-${chapter.title}`} value={String(index)}>
                                                        <span className="min-w-0 flex-1 truncate">{chapterTitle(chapter)}</span>
                                                        <span className="mr-5 text-xs text-muted-foreground tabular-nums">{formatTime(chapter.start)}</span>
                                                    </DropdownMenuRadioItem>
                                                ))}
                                            </DropdownMenuRadioGroup>
                                        </DropdownMenuSubContent>
                                    </DropdownMenuSub>
                                )}
                                <DropdownMenuSub>
                                    <DropdownMenuSubTrigger>
                                        <IconBrandSpeedtest />
                                        Playback Speed
                                        <DropdownMenuShortcut className="tracking-normal">{playbackRate === 1 ? "Normal" : `${playbackRate}x`}</DropdownMenuShortcut>
                                    </DropdownMenuSubTrigger>
                                    <DropdownMenuSubContent className="w-40">
                                        <DropdownMenuRadioGroup value={String(playbackRate)} onValueChange={(value) => changePlaybackRate(Number(value))}>
                                            {speedOptions.map((speed) => (
                                                <DropdownMenuRadioItem key={speed} value={String(speed)}>
                                                    {speed === 1 ? "Normal" : `${speed}x`}
                                                </DropdownMenuRadioItem>
                                            ))}
                                        </DropdownMenuRadioGroup>
                                    </DropdownMenuSubContent>
                                </DropdownMenuSub>
                            </DropdownMenuContent>
                        </DropdownMenu>

                        {/* PiP */}
                        <button type="button" onClick={togglePiP} className="flex h-8 w-8 items-center justify-center rounded-full transition-colors hover:bg-white/10">
                            <IconPictureInPicture size={18} className="text-white" />
                        </button>

                        {/* Theater mode */}
                        <button type="button" title="Theater mode (T)" aria-label="Theater mode" aria-pressed={player.display === "theater"} onClick={() => toggleDisplay("theater")} className="flex h-8 w-8 items-center justify-center rounded-full transition-colors hover:bg-white/10">
                            {player.display === "theater" ? <IconViewportNarrow size={18} className="text-white" /> : <IconViewportWide size={18} className="text-white" />}
                        </button>

                        {/* Fullscreen */}
                        <button type="button" title="Fullscreen (F)" aria-label="Fullscreen" aria-pressed={player.display === "fullscreen"} onClick={() => toggleDisplay("fullscreen")} className="flex h-8 w-8 items-center justify-center rounded-full transition-colors hover:bg-white/10">
                            {player.display === "fullscreen" ? <IconMinimize size={18} className="text-white" /> : <IconMaximize size={18} className="text-white" />}
                        </button>
                    </div>
                </div>
            </div>
        </div>
    );
}
