import { convertFileSrc, invoke } from "@tauri-apps/api/core"

export type Kind = "photo" | "audio" | "video" | "archive"

export interface Entry {
  name: string
  path: string
  directory: boolean
  symlink: boolean
  kind: Kind | null
  mime: string
  size: number
  modified: number | null
}

export interface Listing {
  path: string
  parent: string | null
  entries: Entry[]
  skipped: number
}

export interface Place {
  label: string
  icon: string
  path: string
}

export interface Launch {
  directory: string
  file: string | null
}

export type Theme = "system" | "light" | "dark"
export type View = "grid" | "list"

export interface Settings {
  opacity: number
  theme: Theme
  showHidden: boolean
  view: View
}

export const api = {
  launch: () => invoke<Launch>("launch"),
  places: () => invoke<Place[]>("places"),
  listDirectory: (path: string, hidden: boolean) =>
    invoke<Listing>("list_directory", { path, hidden }),
  resolveLocation: (text: string, base: string) =>
    invoke<{ path: string; directory: boolean }>("resolve_location", {
      text,
      base,
    }),
  createFolder: (directory: string, name: string) =>
    invoke<void>("create_folder", { directory, name }),
  renameEntry: (path: string, name: string) =>
    invoke<void>("rename_entry", { path, name }),
  trashEntry: (path: string) => invoke<void>("trash_entry", { path }),
  transferEntries: (
    sources: string[],
    directory: string,
    cut: boolean,
    drop: boolean
  ) => invoke<string[]>("transfer_entries", { sources, directory, cut, drop }),
  extractArchive: (path: string, directory: string) =>
    invoke<void>("extract_archive", { path, directory }),
  openExternal: (path: string) => invoke<void>("open_external", { path }),
  loadSettings: () => invoke<Settings>("load_settings"),
  saveSettings: (settings: Settings) =>
    invoke<Settings>("save_settings", { settings }),
}

/**
 * Allows the webview to load a photo and returns its URL. The asset protocol
 * serves only photos that were allowed this way.
 */
export async function photoUrl(path: string): Promise<string> {
  await invoke<void>("allow_photo", { path })
  return convertFileSrc(path)
}

/**
 * Returns the URL that media elements use to play a local file. WebKitGTK
 * plays media only from http, blob and file URLs.
 */
export function mediaUrl(path: string): string {
  return `file://${path.split("/").map(encodeURIComponent).join("/")}`
}

export function errorMessage(error: unknown): string {
  if (typeof error === "string") return error
  if (error instanceof Error) return error.message
  return String(error)
}

export function baseName(path: string): string {
  const trimmed = path.length > 1 ? path.replace(/\/+$/, "") : path
  return trimmed.slice(trimmed.lastIndexOf("/") + 1) || "/"
}

export function formatSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`
  const units = ["KB", "MB", "GB", "TB"]
  let value = bytes / 1024
  let unit = 0
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024
    unit += 1
  }
  return `${value.toFixed(value < 10 ? 1 : 0)} ${units[unit]}`
}
