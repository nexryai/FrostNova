// Twilight-cloud controls over the native libmpv rendering surface.
import type React from "react";
import { useEffect, useRef, useState } from "react";

import { IconMaximize, IconMinimize, IconPictureInPicture, IconPlayerPause, IconPlayerPlay, IconSettings, IconViewportNarrow, IconViewportWide, IconVolume, IconVolumeOff } from "@tabler/icons-react";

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
    const changePlaybackRate = (speed: number) => {
        void player.control({ type: "speed", value: speed });
        setShowSpeedMenu(false);
    };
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
                    <div className="group/progress relative h-1.5 cursor-pointer rounded-full bg-white/20" onClick={handleSeek}>
                        {/* Progress */}
                        <div className="absolute h-full rounded-full bg-white" style={{ width: `${duration > 0 ? (currentTime / duration) * 100 : 0}%` }} />
                        {/* Thumb */}
                        <div
                            className="absolute top-1/2 h-3 w-3 -translate-y-1/2 rounded-full bg-white opacity-0 shadow-lg transition-opacity group-hover/progress:opacity-100"
                            style={{
                                left: `${duration > 0 ? (currentTime / duration) * 100 : 0}%`,
                                marginLeft: "-6px",
                            }}
                        />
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
                        {/* Speed */}
                        <div className="relative">
                            <button type="button" aria-label="Playback settings" aria-expanded={showSpeedMenu} onClick={() => setShowSpeedMenu(!showSpeedMenu)} className="flex h-8 w-8 items-center justify-center rounded-full transition-colors hover:bg-white/10">
                                <IconSettings size={18} className="text-white" />
                            </button>
                            {showSpeedMenu && (
                                <div className="absolute right-0 bottom-full mb-2 max-h-[65vh] w-56 overflow-y-auto rounded-lg bg-gray-900/95 p-2 text-white shadow-xl">
                                    {tracks.length > 0 && (
                                        <label className="mb-2 grid gap-1 text-xs">
                                            Audio track
                                            <select
                                                className="appearance-none rounded bg-gray-800 px-2 py-1 text-white"
                                                value={player.aid}
                                                onChange={(event) => {
                                                    void player.control({ type: "audio", value: Number(event.target.value) });
                                                }}
                                            >
                                                {tracks.map((track, index) => (
                                                    <option key={track.id} value={track.id}>
                                                        {index + 1}. {track.name}
                                                    </option>
                                                ))}
                                            </select>
                                        </label>
                                    )}
                                    {chapters.length > 0 && (
                                        <div className="mb-2 grid gap-1 text-xs">
                                            <p>Chapters</p>
                                            <div className="max-h-32 overflow-y-auto">
                                                {chapters.map((chapter, index) => (
                                                    <button
                                                        type="button"
                                                        key={`${chapter.start}-${chapter.title}`}
                                                        className="block w-full truncate rounded px-2 py-1 text-left hover:bg-white/10"
                                                        onClick={() => {
                                                            void player.seek(chapter.start);
                                                            if (player.ended) void player.control({ type: "pause", value: false });
                                                            setShowSpeedMenu(false);
                                                        }}
                                                    >
                                                        {formatTime(chapter.start)} · {chapter.title || `Chapter ${index + 1}`}
                                                    </button>
                                                ))}
                                            </div>
                                        </div>
                                    )}
                                    <p className="px-2 text-xs text-gray-300">Playback speed</p>
                                    {speedOptions.map((speed) => (
                                        <button type="button" key={speed} onClick={() => changePlaybackRate(speed)} className={`block w-full px-4 py-2 text-left text-sm transition-colors hover:bg-white/10 ${playbackRate === speed ? "font-bold text-white" : "text-gray-200"}`}>
                                            {speed}x
                                        </button>
                                    ))}
                                </div>
                            )}
                        </div>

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
