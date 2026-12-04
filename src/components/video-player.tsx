// The player comes from twilight-cloud's VideoPlayer component
// (https://github.com/nexryai/twilight-cloud). FrostNova plays local files,
// so the video element loads the file directly instead of through Shaka
// Player, and the thumbnail capture for uploads is left out.
import type React from "react";
import { forwardRef, useCallback, useEffect, useImperativeHandle, useRef, useState } from "react";

import { IconMaximize, IconPictureInPicture, IconPlayerPause, IconPlayerPlay, IconSettings, IconVolume, IconVolumeOff } from "@tabler/icons-react";

import { api, errorMessage } from "@/lib/api";

interface VideoPlayerProps {
    src: string;
    path: string;
    onOpenWith: () => void;
    onIgnoreSubtitles?: () => void;
}

const AMBIENT_INTERVAL_MS = 500;
const SLOW_START_MS = 12_000;

// WebKitGTK exposes the HTML audioTracks API, which is not in TypeScript's DOM library.
interface AudioTrack {
    id: string;
    label: string;
    language: string;
    enabled: boolean;
}
interface TrackList extends EventTarget, ArrayLike<AudioTrack> {}
function audioTracks(video: HTMLVideoElement | null) {
    return (video as (HTMLVideoElement & { audioTracks?: TrackList }) | null)?.audioTracks;
}

const VideoPlayer = forwardRef<HTMLMediaElement, VideoPlayerProps>(({ src, path, onOpenWith, onIgnoreSubtitles }, ref) => {
    const videoRef = useRef<HTMLVideoElement>(null);
    const ambientRef = useRef<HTMLCanvasElement>(null);
    const previousAmbientRef = useRef<HTMLCanvasElement>(null);
    const containerRef = useRef<HTMLDivElement>(null);
    const controlsTimeoutRef = useRef<ReturnType<typeof setTimeout> | null>(null);

    const [isPlaying, setIsPlaying] = useState(false);
    const [currentTime, setCurrentTime] = useState(0);
    const [duration, setDuration] = useState(0);
    const [volume, setVolume] = useState(1);
    const [isMuted, setIsMuted] = useState(false);
    const [playbackRate, setPlaybackRate] = useState(1);
    const [showSpeedMenu, setShowSpeedMenu] = useState(false);
    const [showControls, setShowControls] = useState(true);
    const [buffered, setBuffered] = useState(0);
    const [isFullWidth, setIsFullWidth] = useState(false);
    const [tracks, setTracks] = useState<{ id: string; name: string; enabled: boolean }[]>([]);
    const [chapters, setChapters] = useState<Awaited<ReturnType<typeof api.videoChapters>>>([]);
    const [chapterError, setChapterError] = useState<string | null>(null);
    const [starting, setStarting] = useState(true);
    const [slowStart, setSlowStart] = useState(false);
    const [mediaError, setMediaError] = useState<string | null>(null);
    const [playError, setPlayError] = useState<string | null>(null);
    const [hasPgs, setHasPgs] = useState(false);
    const troubleshoot = (starting && slowStart) || mediaError !== null;

    const startPlayback = useCallback(() => {
        const video = videoRef.current;
        if (!video) return;
        setPlayError(null);
        setMediaError(null);
        setStarting(true);
        setSlowStart(false);
        if (video.error) {
            video.load();
        }
        void video.play().catch((error) => {
            if (videoRef.current !== video || video.error || error.name === "AbortError") return;
            setPlayError(error.name === "NotAllowedError" ? "Press Play to start the video." : errorMessage(error));
            setStarting(false);
        });
    }, []);

    // Request playback even when WebKit has not finished its metadata preload.
    useEffect(startPlayback, [startPlayback]);

    useEffect(() => {
        if (!starting) return;
        const timer = window.setTimeout(() => setSlowStart(true), SLOW_START_MS);
        return () => window.clearTimeout(timer);
    }, [starting]);

    useEffect(() => {
        if (!troubleshoot || !onIgnoreSubtitles) return;
        let active = true;
        // WebKit's GStreamer text sink can reject PGS and halt the entire MKV.
        void api.fileProperties(path).then(
            ({ media }) => {
                if (active) setHasPgs(media?.streams.some((stream) => stream.codec_name === "hdmv_pgs_subtitle") ?? false);
            },
            () => {},
        );
        return () => {
            active = false;
        };
    }, [path, troubleshoot, onIgnoreSubtitles]);

    useEffect(() => {
        if (!path.toLowerCase().endsWith(".mkv")) return;
        let active = true;
        api.videoChapters(path)
            .then((result) => {
                if (active) setChapters(result);
            })
            .catch((error) => {
                if (active) setChapterError(errorMessage(error));
            });
        return () => {
            active = false;
        };
    }, [path]);

    useEffect(() => {
        const video = videoRef.current;
        const list = audioTracks(video);
        if (!video || !list) return;
        const refresh = () =>
            setTracks(
                Array.from(list, (track, index) => ({
                    id: track.id || String(index),
                    name: [track.label, track.language].filter(Boolean).join(" · ") || `Track ${index + 1}`,
                    enabled: track.enabled,
                })),
            );
        refresh();
        video.addEventListener("loadedmetadata", refresh);
        for (const event of ["addtrack", "removetrack", "change"]) list.addEventListener(event, refresh);
        return () => {
            video.removeEventListener("loadedmetadata", refresh);
            for (const event of ["addtrack", "removetrack", "change"]) list.removeEventListener(event, refresh);
        };
    }, []);

    useImperativeHandle<HTMLMediaElement | null, HTMLMediaElement | null>(ref, () => videoRef.current, []);

    useEffect(() => {
        const video = videoRef.current;
        const canvas = ambientRef.current;
        const previous = previousAmbientRef.current;
        const background = previous?.getContext("2d", { alpha: false });
        const context = canvas?.getContext("2d", { alpha: false });
        if (!video || !canvas || !context || !background) return;

        let lastTime = -1;
        let nextSample = 0;
        let lastDropped = 0;
        let fade: Animation | undefined;
        const sample = () => {
            const now = performance.now();
            if (now < nextSample || document.hidden || video.seeking || video.readyState < HTMLMediaElement.HAVE_CURRENT_DATA || video.currentTime === lastTime) return;
            background.drawImage(canvas, 0, 0);
            context.drawImage(video, 0, 0, canvas.width, canvas.height);
            // Fade the new sample over the last one on the compositor, without reading more video frames.
            fade?.cancel();
            fade = canvas.animate([{ opacity: 0 }, { opacity: 1 }], { duration: AMBIENT_INTERVAL_MS - 50, easing: "ease-in-out" });
            const dropped = video.getVideoPlaybackQuality?.().droppedVideoFrames ?? 0;
            const expensive = performance.now() - now > 12 || dropped > lastDropped;
            nextSample = now + (expensive ? 2000 : AMBIENT_INTERVAL_MS);
            lastDropped = dropped;
            lastTime = video.currentTime;
        };
        const reset = () => {
            context.clearRect(0, 0, canvas.width, canvas.height);
            background.clearRect(0, 0, canvas.width, canvas.height);
            lastTime = -1;
        };
        video.addEventListener("emptied", reset);
        const timer = window.setInterval(sample, AMBIENT_INTERVAL_MS);
        sample();
        return () => {
            window.clearInterval(timer);
            fade?.cancel();
            video.removeEventListener("emptied", reset);
        };
    }, []);

    useEffect(() => {
        const video = videoRef.current;
        if (!video) return;

        const handlePlaying = () => setIsPlaying(true);
        const handlePause = () => setIsPlaying(false);
        const handleTimeUpdate = () => setCurrentTime(video.currentTime);
        const handleDurationChange = () => setDuration(video.duration);
        const handleVolumeChange = () => {
            setVolume(video.volume);
            setIsMuted(video.muted);
        };
        const handleProgress = () => {
            if (video.buffered.length > 0) {
                setBuffered(video.buffered.end(video.buffered.length - 1));
            }
        };

        video.addEventListener("playing", handlePlaying);
        video.addEventListener("pause", handlePause);
        video.addEventListener("timeupdate", handleTimeUpdate);
        video.addEventListener("durationchange", handleDurationChange);
        video.addEventListener("volumechange", handleVolumeChange);
        video.addEventListener("progress", handleProgress);

        return () => {
            video.removeEventListener("playing", handlePlaying);
            video.removeEventListener("pause", handlePause);
            video.removeEventListener("timeupdate", handleTimeUpdate);
            video.removeEventListener("durationchange", handleDurationChange);
            video.removeEventListener("volumechange", handleVolumeChange);
            video.removeEventListener("progress", handleProgress);
        };
    }, []);

    useEffect(() => {
        const video = videoRef.current;
        if (!video) return;

        const checkWidth = () => {
            const videoWidth = video.getBoundingClientRect().width;
            const windowWidth = window.innerWidth;
            setIsFullWidth(Math.abs(videoWidth - windowWidth) < 16);
        };

        const observer = new ResizeObserver(checkWidth);
        observer.observe(video);
        window.addEventListener("resize", checkWidth);

        checkWidth();

        return () => {
            observer.disconnect();
            window.removeEventListener("resize", checkWidth);
        };
    }, []);

    const togglePlay = () => {
        const video = videoRef.current;
        if (!video) return;
        if (video.paused || video.error) {
            startPlayback();
        } else {
            video.pause();
        }
    };

    const handleSeek = (e: React.MouseEvent<HTMLDivElement>) => {
        const video = videoRef.current;
        if (!video) return;
        const rect = e.currentTarget.getBoundingClientRect();
        const pos = (e.clientX - rect.left) / rect.width;
        video.currentTime = pos * video.duration;
    };

    const handleVolumeChange = (e: React.MouseEvent<HTMLDivElement>) => {
        const video = videoRef.current;
        if (!video) return;
        const rect = e.currentTarget.getBoundingClientRect();
        const pos = (e.clientX - rect.left) / rect.width;
        video.volume = Math.max(0, Math.min(1, pos));
        if (video.volume > 0) video.muted = false;
    };

    const toggleMute = () => {
        const video = videoRef.current;
        if (!video) return;
        video.muted = !video.muted;
    };

    const changePlaybackRate = (rate: number) => {
        const video = videoRef.current;
        if (!video) return;
        video.playbackRate = rate;
        setPlaybackRate(rate);
        setShowSpeedMenu(false);
    };

    const togglePiP = async () => {
        const video = videoRef.current;
        if (!video) return;
        try {
            if (document.pictureInPictureElement) {
                await document.exitPictureInPicture();
            } else {
                await video.requestPictureInPicture();
            }
        } catch (e) {
            console.error("PiP Error:", e);
        }
    };

    const toggleFullscreen = async () => {
        const container = containerRef.current;
        if (!container) return;
        try {
            if (!document.fullscreenElement) {
                await container.requestFullscreen();
            } else {
                await document.exitFullscreen();
            }
        } catch (e) {
            console.error("Fullscreen Error:", e);
        }
    };

    const formatTime = (time: number) => {
        const hours = Math.floor(time / 3600);
        const minutes = Math.floor((time % 3600) / 60);
        const seconds = Math.floor(time % 60);
        if (hours > 0) {
            return `${hours}:${minutes.toString().padStart(2, "0")}:${seconds.toString().padStart(2, "0")}`;
        }
        return `${minutes}:${seconds.toString().padStart(2, "0")}`;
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
        <div ref={containerRef} className="group relative mx-auto aspect-video h-full max-w-full overflow-hidden bg-black pb-8" onMouseMove={handleMouseMove} onMouseLeave={handleMouseLeave}>
            <div aria-hidden="true" className="pointer-events-none fixed inset-0 opacity-40">
                <canvas ref={previousAmbientRef} width={4} height={3} className="absolute inset-0 h-full w-full" />
                <canvas ref={ambientRef} width={4} height={3} className="absolute inset-0 h-full w-full" />
            </div>

            <div className="relative z-10 flex h-full w-full items-center justify-center">
                <video
                    ref={videoRef}
                    src={src}
                    preload="metadata"
                    onPlaying={() => {
                        setStarting(false);
                        setSlowStart(false);
                        setPlayError(null);
                    }}
                    onPause={() => {
                        setStarting(false);
                        setSlowStart(false);
                    }}
                    playsInline
                    className={`max-h-full max-w-full cursor-pointer object-contain ${!isFullWidth ? "rounded-lg" : ""}`}
                    onClick={togglePlay}
                    onError={(event) => {
                        const error = event.currentTarget.error;
                        if (!error || error.code === error.MEDIA_ERR_ABORTED) return;
                        setMediaError(error.message || `Media error ${error.code}`);
                        setStarting(false);
                        setIsPlaying(false);
                    }}
                />
                {(troubleshoot || playError) && (
                    <div className="absolute mx-4 max-w-md rounded-lg bg-black/80 px-4 py-3 text-center text-sm text-white">
                        <div role="status">
                            {mediaError ? `This video could not be played. ${mediaError}` : playError || "The video is taking longer than expected to start."}
                            {troubleshoot && hasPgs && <p className="mt-2">This MKV contains Blu-ray PGS subtitles, which can prevent WebKitGTK from playing the video.</p>}
                        </div>
                        {(troubleshoot || playError) && (
                            <div className="mt-2 flex justify-center gap-4">
                                {onIgnoreSubtitles && (
                                    <button type="button" onClick={onIgnoreSubtitles} className="underline">
                                        Play without subtitles
                                    </button>
                                )}
                                {(mediaError || playError) && (
                                    <button type="button" onClick={startPlayback} className="underline">
                                        Retry
                                    </button>
                                )}
                                <button type="button" onClick={onOpenWith} className="underline">
                                    Open with another player
                                </button>
                            </div>
                        )}
                    </div>
                )}
            </div>
            {/* Custom Controls */}
            <div className={`fixed right-0 bottom-0 left-0 z-20 bg-linear-to-t from-black/90 via-black/60 to-transparent p-4 transition-opacity duration-300 ${showControls || showSpeedMenu ? "opacity-100" : "opacity-0"}`}>
                {/* Progress Bar */}
                <div className="mb-4">
                    <div className="group/progress relative h-1.5 cursor-pointer rounded-full bg-white/20" onClick={handleSeek}>
                        {/* Buffered */}
                        <div className="absolute h-full rounded-full bg-white/30" style={{ width: `${(buffered / duration) * 100}%` }} />
                        {/* Progress */}
                        <div className="absolute h-full rounded-full bg-white" style={{ width: `${(currentTime / duration) * 100}%` }} />
                        {/* Thumb */}
                        <div
                            className="absolute top-1/2 h-3 w-3 -translate-y-1/2 rounded-full bg-white opacity-0 shadow-lg transition-opacity group-hover/progress:opacity-100"
                            style={{
                                left: `${(currentTime / duration) * 100}%`,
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
                                    {onIgnoreSubtitles && (
                                        <button type="button" onClick={onIgnoreSubtitles} className="mb-2 block w-full rounded px-2 py-1 text-left hover:bg-white/10">
                                            Play without subtitles
                                        </button>
                                    )}
                                    {tracks.length > 0 && (
                                        <label className="mb-2 grid gap-1 text-xs">
                                            Audio track
                                            <select
                                                className="appearance-none rounded bg-gray-800 px-2 py-1 text-white"
                                                value={tracks.findIndex((t) => t.enabled)}
                                                onChange={(event) => {
                                                    const list = audioTracks(videoRef.current);
                                                    const index = Number(event.target.value);
                                                    if (!list?.[index]) return;
                                                    for (let n = 0; n < list.length; n++) list[n].enabled = n === index;
                                                }}
                                            >
                                                {tracks.map((track, index) => (
                                                    <option key={track.id} value={index}>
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
                                                            const video = videoRef.current;
                                                            if (!video) return;
                                                            const ended = video.ended;
                                                            video.currentTime = chapter.start;
                                                            if (ended) startPlayback();
                                                            setShowSpeedMenu(false);
                                                        }}
                                                    >
                                                        {formatTime(chapter.start)} · {chapter.title || `Chapter ${index + 1}`}
                                                    </button>
                                                ))}
                                            </div>
                                        </div>
                                    )}
                                    {chapterError && <p className="mb-2 text-xs">Chapters unavailable: {chapterError}</p>}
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

                        {/* Fullscreen */}
                        <button type="button" onClick={toggleFullscreen} className="flex h-8 w-8 items-center justify-center rounded-full transition-colors hover:bg-white/10">
                            <IconMaximize size={18} className="text-white" />
                        </button>
                    </div>
                </div>
            </div>
        </div>
    );
});

VideoPlayer.displayName = "VideoPlayer";
export default VideoPlayer;
