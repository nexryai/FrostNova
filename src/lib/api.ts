import { Channel, convertFileSrc, invoke } from "@tauri-apps/api/core";

export type Kind = "photo" | "audio" | "video" | "archive" | "pdf";

export interface Entry {
    name: string;
    path: string;
    directory: boolean;
    symlink: boolean;
    kind: Kind | null;
    mime: string;
    size: number;
    modified: number | null;
    added: number | null;
    placeIcon: string | null;
    /** The original location of an item in the Trash. */
    original: string | null;
}

export interface Listing {
    disk: { total: number; used: number } | null;
    path: string;
    parent: string | null;
    entries: Entry[];
    downloads: boolean;
    trash: boolean;
    skipped: number;
}

/** The location of the Trash view. */
export const TRASH = "trash:///";

export interface Progress {
    doneBytes: number;
    totalBytes: number;
    doneItems: number;
    totalItems: number;
    current: string;
}

function progressChannel(onProgress: (progress: Progress) => void) {
    const channel = new Channel<Progress>();
    channel.onmessage = onProgress;
    return channel;
}

export interface Place {
    label: string;
    icon: string;
    path: string;
}

export interface Launch {
    directory: string;
    file: string | null;
}

export type Theme = "system" | "light" | "dark";
export type View = "grid" | "list";

export type Accent = "sky" | "blue" | "violet" | "pink" | "rose" | "orange" | "amber" | "green" | "teal" | "slate";

export interface Settings {
    favorites: string[];
    theme: Theme;
    accent: Accent;
    showHidden: boolean;
    view: View;
}

export interface AppInfo {
    id: string;
    name: string;
    terminal: boolean;
}

export interface AppChoices {
    mime: string;
    default: string | null;
    recommended: AppInfo[];
    others: AppInfo[];
}

export interface TextFile {
    content: string;
    modified: number | null;
    readOnly: boolean;
}

export interface StorageVolume {
    uuid: string;
    label: string;
    filesystem: string;
    path: string;
    mountpoint: string | null;
    managed: boolean;
}

export interface NetworkDrive {
    name: string;
    username: string;
    protocol: "nfs" | "cifs";
    source: string;
}

export interface NetworkDriveStatus {
    drive: NetworkDrive;
    mountpoint: string;
    mounted: boolean;
}

export interface Checksums {
    md5: string;
    sha256: string;
    sha512: string;
}

export interface FileProperties {
    mime: string;
    size: number;
    modified: number | null;
    permissions: string;
    uid: number;
    gid: number;
    link: string | null;
    media: {
        duration: number | null;
        format: string | null;
        streams: {
            index: number;
            codec_type: string | null;
            codec_name: string | null;
            codec_long_name: string | null;
            profile: string | null;
            bit_rate: string | null;
            width: number | null;
            height: number | null;
            sample_rate: string | null;
            channels: number | null;
            channel_layout: string | null;
            pix_fmt: string | null;
        }[];
    } | null;
    mediaError: string | null;
}

export const api = {
    startPlaybackCopy: (path: string) => invoke<string>("start_playback_copy", { path }),
    playbackCopyStatus: (id: string) => invoke<{ bytes: number; path: string | null }>("playback_copy_status", { id }),
    closePlaybackCopy: (id: string) => invoke<void>("close_playback_copy", { id }),
    videoChapters: (path: string) => invoke<{ start: number; title: string | null }[]>("video_chapters", { path }),
    storageVolumes: () => invoke<StorageVolume[]>("storage_volumes"),
    storageMount: (uuid: string, unmount: boolean) => invoke<void>("storage_mount", { uuid, unmount }),
    networkDrives: () => invoke<NetworkDriveStatus[]>("network_drives"),
    addNetworkDrive: (drive: NetworkDrive) => invoke<NetworkDriveStatus>("add_network_drive", { drive }),
    networkDriveMount: (drive: NetworkDrive, unmount: boolean, password?: string) => invoke<string>("network_drive_mount", { protocol: drive.protocol, source: drive.source, unmount, password }),
    fileProperties: (path: string) => invoke<FileProperties>("file_properties", { path }),
    fileChecksums: (path: string) => invoke<Checksums>("file_checksums", { path }),
    launch: () => invoke<Launch>("launch"),
    places: () => invoke<Place[]>("places"),
    listDirectory: (path: string, hidden: boolean) => invoke<Listing>("list_directory", { path, hidden }),
    resolveLocation: (text: string, base: string) =>
        invoke<{ path: string; directory: boolean }>("resolve_location", {
            text,
            base,
        }),
    createFolder: (directory: string, name: string) => invoke<void>("create_folder", { directory, name }),
    renameEntry: (path: string, name: string) => invoke<void>("rename_entry", { path, name }),
    deleteEntries: (paths: string[], permanently: boolean, onProgress: (progress: Progress) => void) => invoke<string[]>("delete_entries", { paths, permanently, progress: progressChannel(onProgress) }),
    restoreTrash: (paths: string[]) => invoke<string[]>("restore_trash", { paths }),
    emptyTrash: (onProgress: (progress: Progress) => void) => invoke<string[]>("empty_trash", { progress: progressChannel(onProgress) }),
    applicationsFor: (path: string) => invoke<AppChoices>("applications_for", { path }),
    openWith: (id: string, path: string) => invoke<void>("open_with", { id, path }),
    readText: (path: string) => invoke<TextFile | null>("read_text", { path }),
    readPdf: (path: string) => invoke<ArrayBuffer>("read_pdf", { path }),
    writeText: (path: string, content: string, expected: number | null) => invoke<number | null>("write_text", { path, content, expected }),
    transferEntries: (sources: string[], directory: string, cut: boolean, drop: boolean, onProgress: (progress: Progress) => void) => invoke<string[]>("transfer_entries", { sources, directory, cut, drop, progress: progressChannel(onProgress) }),
    extractArchive: (path: string, directory: string) => invoke<void>("extract_archive", { path, directory }),
    openExternal: (path: string) => invoke<void>("open_external", { path }),
    loadSettings: () => invoke<Settings>("load_settings"),
    saveSettings: (settings: Settings) => invoke<Settings>("save_settings", { settings }),
};

/**
 * Allows the webview to load a photo and returns its URL. The asset protocol
 * serves only photos that were allowed this way.
 */
export async function photoUrl(path: string): Promise<string> {
    await invoke<void>("allow_photo", { path });
    return convertFileSrc(path);
}

/**
 * Returns the URL that media elements use to play a local file. WebKitGTK
 * plays media only from http, blob and file URLs.
 */
export function mediaUrl(path: string): string {
    return `file://${path.split("/").map(encodeURIComponent).join("/")}`;
}

export function errorMessage(error: unknown): string {
    if (typeof error === "string") return error;
    if (error instanceof Error) return error.message;
    return String(error);
}

export function baseName(path: string): string {
    const trimmed = path.length > 1 ? path.replace(/\/+$/, "") : path;
    return trimmed.slice(trimmed.lastIndexOf("/") + 1) || "/";
}

export function formatSize(bytes: number): string {
    if (bytes < 1024) return `${bytes} B`;
    const units = ["KB", "MB", "GB", "TB"];
    let value = bytes / 1024;
    let unit = 0;
    while (value >= 1024 && unit < units.length - 1) {
        value /= 1024;
        unit += 1;
    }
    return `${value.toFixed(value < 10 ? 1 : 0)} ${units[unit]}`;
}
