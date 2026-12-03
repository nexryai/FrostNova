import { api, errorMessage, type MediaInfo } from "@/lib/api"

/** Matches the limits enforced by the decoder. */
const MAX_START = 1_000_000
const VIDEO_QUEUE = 8
const AUDIO_AHEAD = 1.0

interface Frame {
  time: number
  pixels: Uint8ClampedArray<ArrayBuffer>
}

const sleep = (ms: number) =>
  new Promise<void>((resolve) => setTimeout(resolve, ms))

/**
 * Plays decoded media with an interface modelled on HTMLMediaElement.
 *
 * The sandboxed decoder sends RGBA frames and PCM samples, so the webview
 * only draws pixels and schedules raw audio. It never parses encoded media.
 * Seeking and rate changes restart the decoder at the new position.
 */
export class MediaEngine extends EventTarget {
  readonly info: MediaInfo
  error: string | null = null

  private readonly audio: AudioContext | null
  private readonly gain: GainNode | null
  private context: CanvasRenderingContext2D | null = null
  private token = 0
  private generation = 0
  private start = 0
  private frameIndex = 0
  private frames: Frame[] = []
  private sources = new Set<AudioBufferSourceNode>()
  private videoDone = true
  private audioDone = true
  private anchored = false
  private anchorContent = 0
  private anchorClock = 0
  private nextAudio = 0
  private wallPausedAt: number | null = 0
  private wallOffset = 0
  /** Whether the audio output drives the clock. */
  private audioClock = false
  private stallCheck: { audio: number; wall: number } | null = null
  private shown = -1
  private isPaused = true
  private isEnded = false
  private isWaiting = false
  private rate = 1
  private level = 1
  private silent = false
  private lastUpdate = 0
  private frame = 0
  private closed = false

  private constructor(info: MediaInfo) {
    super()
    this.info = info
    let audio: AudioContext | null = null
    if (info.audio) {
      try {
        audio = new AudioContext()
      } catch {
        audio = null
      }
    }
    this.audio = audio
    this.audioClock = audio !== null
    this.gain = audio?.createGain() ?? null
    this.gain?.connect(audio!.destination)
    void audio?.suspend()
    this.frame = requestAnimationFrame(this.tick)
  }

  static async open(path: string): Promise<MediaEngine> {
    const engine = new MediaEngine(await api.mediaOpen(path))
    if (engine.info.audio && !engine.audio && !engine.info.video) {
      engine.close()
      throw new Error("Audio output is unavailable")
    }
    void engine.restart(0)
    return engine
  }

  attach(canvas: HTMLCanvasElement | null) {
    this.context = canvas?.getContext("2d", { alpha: false }) ?? null
    if (canvas && this.info.video) {
      canvas.width = this.info.video.width
      canvas.height = this.info.video.height
    }
    this.shown = -1
  }

  get paused() {
    return this.isPaused
  }

  get ended() {
    return this.isEnded
  }

  get duration() {
    return this.info.duration ?? NaN
  }

  get currentTime() {
    const time = this.clock()
    return this.info.duration === null
      ? time
      : Math.min(time, this.info.duration)
  }

  set currentTime(time: number) {
    const limit = this.info.duration ?? MAX_START
    void this.restart(Math.max(0, Math.min(time, limit, MAX_START)))
  }

  seek(time: number) {
    this.currentTime = time
  }

  setPlaybackRate(rate: number) {
    this.playbackRate = rate
  }

  setVolume(volume: number) {
    this.volume = volume
  }

  setMuted(muted: boolean) {
    this.muted = muted
  }

  get playbackRate() {
    return this.rate
  }

  set playbackRate(rate: number) {
    if (rate === this.rate) return
    const position = this.clock()
    this.rate = rate
    if (this.audio) {
      // The decoder changes tempo without changing pitch.
      void this.restart(position)
    } else {
      this.anchorContent = position
      this.anchorClock = this.now()
    }
    this.emit("ratechange")
  }

  get volume() {
    return this.level
  }

  set volume(volume: number) {
    this.level = Math.max(0, Math.min(1, volume))
    this.applyVolume()
  }

  get muted() {
    return this.silent
  }

  set muted(muted: boolean) {
    this.silent = muted
    this.applyVolume()
  }

  /** The content time up to which data has been decoded. */
  get buffered() {
    const last = this.frames.at(-1)
    if (this.info.video) return last ? last.time : this.clock()
    if (!this.anchored) return this.start
    return this.anchorContent + (this.nextAudio - this.anchorClock) * this.rate
  }

  async play() {
    if (this.closed) return
    if (this.isEnded) {
      this.isEnded = false
      await this.restart(0)
    }
    if (!this.isPaused) return
    this.isPaused = false
    if (this.wallPausedAt !== null) {
      this.wallOffset += performance.now() / 1000 - this.wallPausedAt
      this.wallPausedAt = null
    }
    try {
      await this.audio?.resume()
    } catch (error) {
      console.warn("Audio output is unavailable:", error)
    }
    if (this.audio && this.audio.state !== "running") this.useWallClock()
    this.emit("play")
    if (!this.isWaiting) this.emit("playing")
  }

  pause() {
    if (this.isPaused) return
    this.isPaused = true
    this.wallPausedAt = performance.now() / 1000
    void this.audio?.suspend()
    this.emit("pause")
  }

  close() {
    if (this.closed) return
    this.closed = true
    this.token += 1
    cancelAnimationFrame(this.frame)
    for (const source of this.sources) source.stop()
    void this.audio?.close()
    void api.mediaClose(this.info.id)
  }

  private emit(type: string) {
    this.dispatchEvent(new Event(type))
  }

  private applyVolume() {
    if (this.gain) this.gain.gain.value = this.silent ? 0 : this.level
    this.emit("volumechange")
  }

  /** Seconds on the clock that drives playback. */
  /**
   * Keeps playback moving on the system clock when the audio output does not
   * advance, for example without a sound server.
   */
  private useWallClock() {
    if (!this.audioClock) return
    const position = this.clock()
    this.audioClock = false
    this.anchorContent = position
    this.anchorClock = this.now()
  }

  private now() {
    if (this.audioClock && this.audio) return this.audio.currentTime
    const wall = this.wallPausedAt ?? performance.now() / 1000
    return wall - this.wallOffset
  }

  private clock() {
    if (!this.anchored) return this.anchorContent
    return (
      this.anchorContent +
      Math.max(0, this.now() - this.anchorClock) * this.rate
    )
  }

  private async restart(at: number) {
    const token = ++this.token
    for (const source of this.sources) source.stop()
    this.sources.clear()
    this.frames = []
    this.frameIndex = 0
    this.start = at
    this.anchorContent = at
    this.anchored = false
    this.videoDone = !this.info.video
    this.audioDone = !this.audio
    this.isEnded = false
    this.shown = -1
    this.setWaiting(true)
    this.emit("timeupdate")
    try {
      const generation = await api.mediaStart(this.info.id, at, this.rate)
      if (token !== this.token) return
      this.generation = generation
    } catch (error) {
      if (token === this.token) this.fail(error)
      return
    }
    void this.pumpVideo(token)
    void this.pumpAudio(token)
  }

  private fail(error: unknown) {
    this.error = errorMessage(error)
    this.pause()
    this.emit("error")
  }

  private setWaiting(waiting: boolean) {
    if (waiting === this.isWaiting) return
    this.isWaiting = waiting
    this.emit(waiting ? "waiting" : "canplay")
    if (!waiting && !this.isPaused) this.emit("playing")
  }

  /** Reads the next chunk of a stream, or returns null when it is stale. */
  private async read(token: number, stream: "video" | "audio") {
    for (;;) {
      if (token !== this.token) return null
      try {
        const data = await api.mediaRead(this.info.id, this.generation, stream)
        return token === this.token ? data : null
      } catch (error) {
        if (token !== this.token || error === "stale") return null
        if (error === "pending") continue
        if (stream === "audio" && this.info.video) {
          // A video stays watchable when only its audio cannot be decoded.
          console.warn("Audio decoding failed:", error)
          return new ArrayBuffer(0)
        }
        this.fail(error)
        return null
      }
    }
  }

  private async pumpVideo(token: number) {
    const video = this.info.video
    if (!video) return
    const size = video.width * video.height * 4
    while (token === this.token && !this.videoDone) {
      if (this.frames.length >= VIDEO_QUEUE) {
        await sleep(10)
        continue
      }
      const data = await this.read(token, "video")
      if (data === null) return
      if (data.byteLength === 0) {
        this.videoDone = true
        break
      }
      for (let offset = 0; offset + size <= data.byteLength; offset += size) {
        this.frames.push({
          time: this.start + this.frameIndex / video.fps,
          pixels: new Uint8ClampedArray(data, offset, size),
        })
        this.frameIndex += 1
      }
      if (!this.audioClock && !this.anchored) {
        this.anchored = true
        this.anchorClock = this.now()
      }
    }
  }

  private async pumpAudio(token: number) {
    const audio = this.audio
    if (!audio || !this.gain) return
    const { sampleRate, channels } = this.info
    while (token === this.token && !this.audioDone) {
      if (this.anchored && this.nextAudio - audio.currentTime > AUDIO_AHEAD) {
        await sleep(50)
        continue
      }
      const data = await this.read(token, "audio")
      if (data === null) return
      if (data.byteLength === 0) {
        this.audioDone = true
        break
      }
      const samples = new Int16Array(
        data,
        0,
        Math.floor(data.byteLength / 2 / channels) * channels
      )
      const length = samples.length / channels
      if (length === 0) continue
      const buffer = audio.createBuffer(channels, length, sampleRate)
      for (let channel = 0; channel < channels; channel += 1) {
        const output = buffer.getChannelData(channel)
        for (let index = 0; index < length; index += 1) {
          output[index] = samples[index * channels + channel] / 32768
        }
      }
      const now = audio.currentTime
      if (!this.audioClock) {
        if (!this.anchored && !this.info.video) {
          this.anchored = true
          this.anchorClock = this.now()
        }
        if (this.nextAudio < now) this.nextAudio = now
      } else if (!this.anchored) {
        this.anchored = true
        this.nextAudio = now + 0.05
        this.anchorClock = this.nextAudio
      } else if (this.nextAudio < now + 0.01) {
        // Hold the clock while audio catches up after an underrun.
        const lag = now + 0.05 - this.nextAudio
        this.nextAudio += lag
        this.anchorClock += lag
      }
      const source = audio.createBufferSource()
      source.buffer = buffer
      source.connect(this.gain)
      source.onended = () => this.sources.delete(source)
      source.start(this.nextAudio)
      this.sources.add(source)
      this.nextAudio += length / sampleRate
    }
    if (token === this.token && !this.anchored) {
      // Without any audio, the clock still has to start for the video.
      this.anchored = true
      this.anchorClock = this.now()
    }
  }

  private draw(frame: Frame) {
    const video = this.info.video
    if (!this.context || !video) return
    this.context.putImageData(
      new ImageData(frame.pixels, video.width, video.height),
      0,
      0
    )
  }

  private tick = () => {
    this.frame = requestAnimationFrame(this.tick)
    const time = this.clock()
    const video = this.info.video
    if (video) {
      let next: Frame | undefined
      while (
        this.frames.length > 0 &&
        this.frames[0].time <= time + 0.5 / video.fps
      ) {
        next = this.frames.shift()
      }
      if (next) {
        this.draw(next)
        this.shown = next.time
      }
    }
    this.setWaiting(
      video
        ? this.shown < 0 && !this.videoDone
        : !this.anchored && !this.audioDone
    )
    const audioDrained =
      !this.audio ||
      (this.audioClock
        ? this.audioDone && this.audio.currentTime >= this.nextAudio
        : this.audioDone ||
          (this.info.duration !== null && time >= this.info.duration))
    const videoDrained = !video || (this.videoDone && this.frames.length === 0)
    if (!this.isPaused && audioDrained && videoDrained && !this.isWaiting) {
      this.isEnded = true
      this.pause()
      this.emit("timeupdate")
      this.emit("ended")
      return
    }
    const now = performance.now()
    if (this.audioClock && this.audio && !this.isPaused && this.anchored) {
      const check = this.stallCheck
      if (!check || this.audio.currentTime !== check.audio) {
        this.stallCheck = { audio: this.audio.currentTime, wall: now }
      } else if (now - check.wall > 1000) {
        console.warn("The audio clock stopped; using the system clock")
        this.useWallClock()
      }
    } else {
      this.stallCheck = null
    }
    if (now - this.lastUpdate > 200) {
      this.lastUpdate = now
      this.emit("timeupdate")
      this.emit("progress")
    }
  }
}
