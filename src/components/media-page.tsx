// The page layout follows twilight-cloud's player page
// (https://github.com/nexryai/twilight-cloud).
import { useEffect, useRef, useState } from "react"

import {
  IconAlertTriangle,
  IconCalendarEvent,
  IconFileInfo,
  IconTrashX,
  IconX,
} from "@tabler/icons-react"

import VideoPlayer from "@/components/video-player"
import { mediaUrl, type Entry } from "@/lib/api"

interface MediaPageProps {
  entry: Entry
  onClose: () => void
  onTrash: () => void
}

export default function MediaPage({ entry, onClose, onTrash }: MediaPageProps) {
  const [error, setError] = useState<{ path: string; message: string } | null>(
    null
  )
  const videoRef = useRef<HTMLVideoElement | null>(null)
  const url = mediaUrl(entry.path)
  const failure = error?.path === entry.path ? error.message : null

  useEffect(() => {
    const handleKey = (event: KeyboardEvent) => {
      const video = videoRef.current
      if (!video || event.ctrlKey || event.altKey || event.metaKey) return
      if (event.key === " " || event.key === "k") {
        event.preventDefault()
        if (video.paused) void video.play()
        else video.pause()
      } else if (event.key === "ArrowLeft" || event.key === "ArrowRight") {
        event.preventDefault()
        video.currentTime += event.key === "ArrowLeft" ? -5 : 5
      } else if (event.key === "m") {
        video.muted = !video.muted
      }
    }
    window.addEventListener("keydown", handleKey)
    return () => window.removeEventListener("keydown", handleKey)
  }, [])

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
          {failure ? (
            <div className="flex h-full w-full flex-col items-center justify-center gap-3 text-gray-300">
              <IconAlertTriangle size={32} />
              <p className="max-w-md text-center text-sm">{failure}</p>
            </div>
          ) : (
            <div className="h-full overflow-hidden">
              <VideoPlayer
                ref={videoRef}
                src={url}
                audioOnly={entry.kind === "audio"}
                onError={() => {
                  const detail = videoRef.current?.error?.message
                  setError({
                    path: entry.path,
                    message:
                      "This file cannot be played. Install the GStreamer plugins for its format." +
                      (detail ? ` (${detail})` : ""),
                  })
                }}
              />
            </div>
          )}
        </div>
      </div>
    </div>
  )
}
