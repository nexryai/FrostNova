// An audio player in the style of twilight-cloud's VideoPlayer
// (https://github.com/nexryai/twilight-cloud): the same progress bar, round
// controls and speed menu, laid out for music with the directory as a queue.
import type React from "react";
import { forwardRef, useEffect, useImperativeHandle, useRef, useState } from "react";

import { IconMusic, IconPlayerPauseFilled, IconPlayerPlayFilled, IconPlayerSkipBackFilled, IconPlayerSkipForwardFilled, IconRepeat, IconRepeatOnce, IconSettings, IconVolume, IconVolumeOff } from "@tabler/icons-react";

import { type Entry, formatSize } from "@/lib/api";

type Repeat = "off" | "all" | "one";

interface AudioPlayerProps {
    src: string;
    entry: Entry;
    tracks: Entry[];
    onSelect: (entry: Entry) => void;
    onError?: () => void;
}

/** A stable hue for the artwork of each track. */
function hueOf(name: string) {
    let hash = 0;
    for (const character of name) {
        hash = (hash * 31 + character.charCodeAt(0)) | 0;
    }
    return Math.abs(hash) % 360;
}

const formatTime = (time: number) => {
    if (!Number.isFinite(time)) return "0:00";
    const hours = Math.floor(time / 3600);
    const minutes = Math.floor((time % 3600) / 60);
    const seconds = Math.floor(time % 60);
    if (hours > 0) {
        return `${hours}:${minutes.toString().padStart(2, "0")}:${seconds.toString().padStart(2, "0")}`;
    }
    return `${minutes}:${seconds.toString().padStart(2, "0")}`;
};

const AudioPlayer = forwardRef<HTMLMediaElement, AudioPlayerProps>(({ src, entry, tracks, onSelect, onError }, ref) => {
    const audioRef = useRef<HTMLAudioElement>(null);
    const [isPlaying, setIsPlaying] = useState(false);
    const [currentTime, setCurrentTime] = useState(0);
    const [duration, setDuration] = useState(0);
    const [volume, setVolume] = useState(1);
    const [isMuted, setIsMuted] = useState(false);
    const [playbackRate, setPlaybackRate] = useState(1);
    const [showSpeedMenu, setShowSpeedMenu] = useState(false);
    const [buffered, setBuffered] = useState(0);
    const [repeat, setRepeat] = useState<Repeat>("off");

    useImperativeHandle<HTMLMediaElement | null, HTMLMediaElement | null>(ref, () => audioRef.current, []);

    const index = tracks.findIndex((track) => track.path === entry.path);
    const previous = index > 0 ? tracks[index - 1] : undefined;
    const next = index >= 0 && index < tracks.length - 1 ? tracks[index + 1] : repeat === "all" && tracks.length > 1 ? tracks[0] : undefined;
    const title = entry.name.replace(/\.[^.]+$/, "") || entry.name;
    const format = entry.name.includes(".") ? entry.name.slice(entry.name.lastIndexOf(".") + 1).toUpperCase() : entry.mime.replace(/^audio\//, "");
    const hue = hueOf(entry.name);

    useEffect(() => {
        const audio = audioRef.current;
        if (!audio) return;

        const handlePlay = () => setIsPlaying(true);
        const handlePause = () => setIsPlaying(false);
        const handleTimeUpdate = () => setCurrentTime(audio.currentTime);
        const handleDurationChange = () => setDuration(audio.duration);
        const handleVolumeChange = () => {
            setVolume(audio.volume);
            setIsMuted(audio.muted);
        };
        const handleProgress = () => {
            if (audio.buffered.length > 0) {
                setBuffered(audio.buffered.end(audio.buffered.length - 1));
            }
        };

        audio.addEventListener("play", handlePlay);
        audio.addEventListener("pause", handlePause);
        audio.addEventListener("timeupdate", handleTimeUpdate);
        audio.addEventListener("durationchange", handleDurationChange);
        audio.addEventListener("volumechange", handleVolumeChange);
        audio.addEventListener("progress", handleProgress);

        return () => {
            audio.removeEventListener("play", handlePlay);
            audio.removeEventListener("pause", handlePause);
            audio.removeEventListener("timeupdate", handleTimeUpdate);
            audio.removeEventListener("durationchange", handleDurationChange);
            audio.removeEventListener("volumechange", handleVolumeChange);
            audio.removeEventListener("progress", handleProgress);
        };
    }, []);

    // A new track starts at the chosen speed.
    // biome-ignore lint/correctness/useExhaustiveDependencies: Switching sources can reset the element's playback rate.
    useEffect(() => {
        const audio = audioRef.current;
        if (audio) audio.playbackRate = playbackRate;
    }, [src, playbackRate]);

    const togglePlay = () => {
        const audio = audioRef.current;
        if (!audio) return;
        if (audio.paused) {
            audio.play();
        } else {
            audio.pause();
        }
    };

    const handleSeek = (e: React.MouseEvent<HTMLDivElement>) => {
        const audio = audioRef.current;
        if (!audio || !Number.isFinite(audio.duration)) return;
        const rect = e.currentTarget.getBoundingClientRect();
        const pos = (e.clientX - rect.left) / rect.width;
        audio.currentTime = pos * audio.duration;
    };

    const handleVolumeChange = (e: React.MouseEvent<HTMLDivElement>) => {
        const audio = audioRef.current;
        if (!audio) return;
        const rect = e.currentTarget.getBoundingClientRect();
        const pos = (e.clientX - rect.left) / rect.width;
        audio.volume = Math.max(0, Math.min(1, pos));
        if (audio.volume > 0) audio.muted = false;
    };

    const toggleMute = () => {
        const audio = audioRef.current;
        if (!audio) return;
        audio.muted = !audio.muted;
    };

    const skipBack = () => {
        const audio = audioRef.current;
        // Like most players, the first press restarts the current track.
        if (audio && (audio.currentTime > 3 || !previous)) {
            audio.currentTime = 0;
        } else if (previous) {
            onSelect(previous);
        }
    };

    const speedOptions = [0.5, 0.75, 1, 1.25, 1.5, 2];
    const progress = duration > 0 ? (currentTime / duration) * 100 : 0;
    const RepeatIcon = repeat === "one" ? IconRepeatOnce : IconRepeat;

    return (
        <div className="relative flex h-full w-full overflow-hidden bg-black text-white">
            {/* Ambient light */}
            <div className={`pointer-events-none absolute -top-1/4 -left-1/4 size-[70%] animate-[ambient-drift_18s_ease-in-out_infinite] rounded-full opacity-40 blur-[120px] transition-opacity duration-1000 ${isPlaying ? "" : "opacity-20 [animation-play-state:paused]"}`} style={{ background: "var(--brand)" }} />
            <div
                className={`pointer-events-none absolute -right-1/4 -bottom-1/4 size-[70%] animate-[ambient-drift_24s_ease-in-out_infinite_reverse] rounded-full opacity-40 blur-[120px] transition-opacity duration-1000 ${isPlaying ? "" : "opacity-20 [animation-play-state:paused]"}`}
                style={{ background: `oklch(0.6 0.18 ${hue})` }}
            />

            <audio
                ref={audioRef}
                src={src}
                autoPlay
                loop={repeat === "one"}
                onError={onError}
                onEnded={() => {
                    if (next) onSelect(next);
                }}
            />

            <div className="relative z-10 flex min-w-0 flex-1 flex-col items-center justify-center gap-7 px-8 pt-28 pb-10">
                {/* Artwork */}
                <button
                    type="button"
                    onClick={togglePlay}
                    className={`flex aspect-square max-h-[32vh] min-h-24 w-full max-w-60 cursor-pointer items-center justify-center rounded-3xl shadow-2xl ring-1 ring-white/10 transition-transform duration-500 ${isPlaying ? "scale-100" : "scale-95"}`}
                    style={{
                        background: `linear-gradient(135deg, oklch(0.55 0.16 ${hue}), oklch(0.28 0.09 ${(hue + 70) % 360}))`,
                    }}
                >
                    <IconMusic className="size-1/3 text-white/85" stroke={1.25} />
                </button>

                {/* Title */}
                <div className="flex max-w-xl min-w-0 flex-col items-center gap-1 text-center">
                    <p className="w-full truncate text-2xl drop-shadow-lg">{title}</p>
                    <p className="font-mono text-sm text-gray-300">
                        {format} · {formatSize(entry.size)}
                    </p>
                </div>

                {/* Progress Bar */}
                <div className="w-full max-w-xl">
                    <div className="group/progress relative h-1.5 cursor-pointer rounded-full bg-white/20" onClick={handleSeek}>
                        {/* Buffered */}
                        <div
                            className="absolute h-full rounded-full bg-white/30"
                            style={{
                                width: `${duration > 0 ? (buffered / duration) * 100 : 0}%`,
                            }}
                        />
                        {/* Progress */}
                        <div className="absolute h-full rounded-full bg-white" style={{ width: `${progress}%` }} />
                        {/* Thumb */}
                        <div className="absolute top-1/2 h-3 w-3 -translate-y-1/2 rounded-full bg-white opacity-0 shadow-lg transition-opacity group-hover/progress:opacity-100" style={{ left: `${progress}%`, marginLeft: "-6px" }} />
                    </div>
                    <div className="mt-2 flex justify-between text-xs font-medium text-gray-300 tabular-nums">
                        <span>{formatTime(currentTime)}</span>
                        <span>{formatTime(duration)}</span>
                    </div>
                </div>

                {/* Controls */}
                <div className="flex items-center gap-3">
                    <button
                        type="button"
                        aria-label={`Repeat: ${repeat}`}
                        title={repeat === "off" ? "Repeat directory" : repeat === "all" ? "Repeat this track" : "Turn off repeat"}
                        onClick={() => setRepeat(repeat === "off" ? "all" : repeat === "all" ? "one" : "off")}
                        className={`relative flex h-10 w-10 items-center justify-center rounded-full transition-colors hover:bg-white/10 ${repeat === "off" ? "text-white/50" : "text-white"}`}
                    >
                        <RepeatIcon size={18} />
                        {repeat !== "off" && <span className="absolute bottom-1 size-1 rounded-full bg-white" />}
                    </button>
                    <button type="button" aria-label="Previous track" onClick={skipBack} className="flex h-12 w-12 items-center justify-center rounded-full transition-colors hover:bg-white/10">
                        <IconPlayerSkipBackFilled size={22} className="text-white" />
                    </button>
                    <button type="button" aria-label={isPlaying ? "Pause" : "Play"} onClick={togglePlay} className="flex h-16 w-16 items-center justify-center rounded-full bg-white text-black shadow-lg transition-transform hover:scale-105 active:scale-95">
                        {isPlaying ? <IconPlayerPauseFilled size={28} /> : <IconPlayerPlayFilled size={28} className="ml-0.5" />}
                    </button>
                    <button type="button" aria-label="Next track" disabled={!next} onClick={() => next && onSelect(next)} className="flex h-12 w-12 items-center justify-center rounded-full transition-colors hover:bg-white/10 disabled:opacity-30 disabled:hover:bg-transparent">
                        <IconPlayerSkipForwardFilled size={22} className="text-white" />
                    </button>

                    {/* Speed */}
                    <div className="relative">
                        <button type="button" aria-label="Playback speed" onClick={() => setShowSpeedMenu(!showSpeedMenu)} className="flex h-10 w-10 items-center justify-center rounded-full transition-colors hover:bg-white/10">
                            <IconSettings size={18} className="text-white" />
                        </button>
                        {showSpeedMenu && (
                            <div className="absolute bottom-full left-1/2 z-20 mb-2 w-32 -translate-x-1/2 overflow-hidden rounded-lg bg-gray-800/50 shadow-xl backdrop-blur-sm">
                                {speedOptions.map((speed) => (
                                    <button
                                        type="button"
                                        key={speed}
                                        onClick={() => {
                                            setPlaybackRate(speed);
                                            setShowSpeedMenu(false);
                                        }}
                                        className={`block w-full px-4 py-2 text-left text-sm transition-colors hover:bg-white/10 ${playbackRate === speed ? "font-bold text-white" : "text-gray-200"}`}
                                    >
                                        {speed}x
                                    </button>
                                ))}
                            </div>
                        )}
                    </div>
                </div>

                {/* Volume */}
                <div className="flex w-full max-w-56 items-center gap-2">
                    <button type="button" aria-label={isMuted ? "Unmute" : "Mute"} onClick={toggleMute} className="flex h-8 w-8 shrink-0 items-center justify-center rounded-full transition-colors hover:bg-white/10">
                        {isMuted || volume === 0 ? <IconVolumeOff size={18} className="text-white" /> : <IconVolume size={18} className="text-white" />}
                    </button>
                    <div className="relative h-1 flex-1 cursor-pointer rounded-full bg-white/20" onClick={handleVolumeChange}>
                        <div className="absolute h-full rounded-full bg-white" style={{ width: `${isMuted ? 0 : volume * 100}%` }} />
                    </div>
                </div>
            </div>

            {/* Queue */}
            {tracks.length > 1 && (
                <aside className="relative z-10 hidden w-72 shrink-0 flex-col border-l border-white/10 bg-black/20 pt-24 backdrop-blur-md lg:flex">
                    <p className="px-5 pt-3 pb-3 text-sm font-medium text-gray-300">In This Directory</p>
                    <div className="flex-1 overflow-y-auto px-2 pb-4">
                        {tracks.map((track, position) => {
                            const current = track.path === entry.path;
                            return (
                                <button type="button" key={track.path} onClick={() => !current && onSelect(track)} className={`flex w-full items-center gap-3 rounded-lg px-3 py-2 text-left text-sm transition-colors hover:bg-white/10 ${current ? "bg-white/10 text-white" : "text-gray-300"}`}>
                                    <span className="w-5 shrink-0 text-right text-xs text-gray-400 tabular-nums">{current && isPlaying ? <IconPlayerPlayFilled size={12} className="ml-auto text-white" /> : position + 1}</span>
                                    <span className="truncate">{track.name}</span>
                                </button>
                            );
                        })}
                    </div>
                </aside>
            )}
        </div>
    );
});

AudioPlayer.displayName = "AudioPlayer";
export default AudioPlayer;
