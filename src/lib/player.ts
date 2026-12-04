import { useEffect, useRef, useState } from "react";

import { invoke } from "@tauri-apps/api/core";

import { errorMessage } from "@/lib/api";

interface Details {
    tracks: { id: number; name: string }[];
    chapters: { title: string; start: number }[];
}
interface Status {
    time: number;
    duration: number;
    volume: number;
    muted: boolean;
    paused: boolean;
    ended: boolean;
    speed: number;
    aid: number;
    details: Details | null;
}
type Viewport = [left: number, top: number, right: number, bottom: number];
type Control = { type: "pause" | "mute" | "compact"; value: boolean } | { type: "volume" | "speed" | "seek" | "audio"; value: number } | { type: "viewport"; value: Viewport };
const initial: Status = { time: 0, duration: 0, volume: 100, muted: false, paused: true, ended: false, speed: 1, aid: 0, details: null };

export function usePlayer(path: string) {
    const [status, setStatus] = useState(initial);
    const [error, setError] = useState<string | null>(null);
    const session = useRef<number | null>(null);
    const viewport = useRef<Viewport | null>(null);

    useEffect(() => {
        let active = true;
        let timer: ReturnType<typeof setTimeout>;
        let details: Details | null = null;
        const close = (id: number) => void invoke("player_close", { id }).catch(console.error);
        const poll = async (id: number) => {
            const next = await invoke<Status>("player_status", { id, metadata: !details });
            if (!active) return;
            details = next.details ?? details;
            setStatus({ ...next, details });
            timer = setTimeout(() => void poll(id).catch(fail), 200);
        };
        const fail = (e: unknown) => {
            if (active) setError(errorMessage(e));
        };
        setError(null);
        setStatus(initial);
        void invoke<number>("player_open", { path })
            .then((id) => {
                if (!active) return close(id);
                session.current = id;
                if (viewport.current) void invoke("player_control", { id, control: { type: "viewport", value: viewport.current } }).catch(fail);
                return poll(id);
            })
            .catch(fail);
        return () => {
            active = false;
            clearTimeout(timer);
            if (session.current !== null) close(session.current);
            session.current = null;
        };
    }, [path]);

    const control = async (control: Control) => {
        const id = session.current;
        if (id === null) return;
        try {
            await invoke("player_control", { id, control });
        } catch (e) {
            if (id === session.current) setError(errorMessage(e));
        }
    };
    const seek = (time: number) => control({ type: "seek", value: Math.min(status.duration, Math.max(0, time)) });
    const play = async () => {
        if (status.ended) await seek(0);
        await control({ type: "pause", value: false });
    };
    /** Places the native video inside the box the interface reserves for it. */
    const setViewport = (value: Viewport) => {
        viewport.current = value;
        return control({ type: "viewport", value });
    };
    const toggle = () => (status.paused || status.ended ? play() : control({ type: "pause", value: true }));
    return { ...status, control, error, seek, play, toggle, setViewport };
}

export type Player = ReturnType<typeof usePlayer>;

export function formatTime(time: number) {
    const hours = Math.floor(time / 3600);
    const minutes = Math.floor((time % 3600) / 60);
    const seconds = Math.floor(time % 60)
        .toString()
        .padStart(2, "0");
    return hours ? `${hours}:${String(minutes).padStart(2, "0")}:${seconds}` : `${minutes}:${seconds}`;
}
