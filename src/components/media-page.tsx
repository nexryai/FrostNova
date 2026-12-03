// The page layout follows twilight-cloud's player page
// (https://github.com/nexryai/twilight-cloud).
import { useEffect, useState } from "react"

import {
  IconAlertTriangle,
  IconCalendarEvent,
  IconFileInfo,
  IconLoader2,
  IconTrashX,
  IconX,
} from "@tabler/icons-react"

import VideoPlayer from "@/components/video-player"
import type { Entry } from "@/lib/api"
import { errorMessage } from "@/lib/api"
import { MediaEngine } from "@/lib/media-engine"

interface MediaPageProps {
  entry: Entry
  onClose: () => void
  onTrash: () => void
}

export default function MediaPage({ entry, onClose, onTrash }: MediaPageProps) {
  const [engine, setEngine] = useState<MediaEngine | null>(null)
  const [error, setError] = useState<string | null>(null)

  useEffect(() => {
    let opened: MediaEngine | null = null
    let cancelled = false
    const handleError = () => setError(opened?.error ?? "Playback failed")
    MediaEngine.open(entry.path)
      .then((engine) => {
        if (cancelled) {
          engine.close()
          return
        }
        opened = engine
        engine.addEventListener("error", handleError)
        setEngine(engine)
        void engine.play()
      })
      .catch((error) => {
        if (!cancelled) setError(errorMessage(error))
      })
    return () => {
      cancelled = true
      opened?.removeEventListener("error", handleError)
      opened?.close()
    }
  }, [entry.path])

  useEffect(() => {
    if (!engine) return
    const handleKey = (event: KeyboardEvent) => {
      if (event.ctrlKey || event.altKey || event.metaKey) return
      if (event.key === " " || event.key === "k") {
        event.preventDefault()
        if (engine.paused) void engine.play()
        else engine.pause()
      } else if (event.key === "ArrowLeft" || event.key === "ArrowRight") {
        event.preventDefault()
        engine.seek(engine.currentTime + (event.key === "ArrowLeft" ? -5 : 5))
      } else if (event.key === "m") {
        engine.setMuted(!engine.muted)
      }
    }
    window.addEventListener("keydown", handleKey)
    return () => window.removeEventListener("keydown", handleKey)
  }, [engine])

  return (
    <div className="fixed inset-0 flex items-center justify-center overflow-hidden bg-black">
      <div className="flex h-full w-full flex-col">
        <div
          data-tauri-drag-region
          className="z-10 flex flex-none items-start justify-between p-8 transition-opacity duration-500 ease-in-out"
        >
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
          <div className="flex items-center gap-4">
            <div className="flex items-center overflow-hidden rounded-full border border-white/10 bg-black/20 text-white">
              <button
                type="button"
                title="Move to Trash"
                onClick={onTrash}
                className="flex cursor-pointer items-center gap-2 px-6 py-3 transition-colors hover:bg-white/20"
              >
                <IconTrashX size={20} />
              </button>
            </div>
            <div className="flex items-center overflow-hidden rounded-full border border-white/10 bg-black/20 text-white">
              <button
                type="button"
                title="Back to files"
                onClick={onClose}
                className="flex cursor-pointer items-center gap-2 border-l border-white/10 px-6 py-3 transition-colors hover:bg-white/20"
              >
                <IconX size={20} />
              </button>
            </div>
          </div>
        </div>

        <div className="relative min-h-0 flex-1">
          {error ? (
            <div className="flex h-full w-full flex-col items-center justify-center gap-3 text-gray-300">
              <IconAlertTriangle size={32} />
              <p className="max-w-md text-center text-sm">{error}</p>
            </div>
          ) : engine ? (
            <div className="h-full overflow-hidden">
              <VideoPlayer engine={engine} />
            </div>
          ) : (
            <div className="flex h-full w-full animate-pulse items-center justify-center bg-black text-gray-400">
              <IconLoader2 className="animate-spin" size={28} />
            </div>
          )}
        </div>
      </div>
    </div>
  )
}
