import { listen } from "@tauri-apps/api/event";
import { api, type AudioInfo, type Par } from "./api";
import { epubUrl, isVideoPath, mediaUrl } from "./util";

/** Something the engine can play: a standalone file, or audio/video inside the EPUB. */
export interface Source {
  /** Remembered-position key: the file path, or `bookPath::entryName`. */
  key: string;
  /** Media URL (`media://` for standalone files, `epub://` for entries). */
  src: string;
  info: AudioInfo;
  coverUrl: string | null;
  /** True for video: the picture is shown in the stage. */
  isVideo: boolean;
}

const POSITION_KEY = "spinewriter.audio-positions";
const SAVE_EVERY_MS = 5000;
const TICK_MS = 50;
const SPEEDS = [0.75, 1, 1.25, 1.5, 2];

/** Remembered playback positions (seconds), keyed by source key. */
function readPositions(): Record<string, number> {
  try {
    return JSON.parse(localStorage.getItem(POSITION_KEY) ?? "{}") as Record<string, number>;
  } catch {
    return {};
  }
}

function writePosition(key: string, seconds: number): void {
  try {
    const all = readPositions();
    all[key] = seconds;
    localStorage.setItem(POSITION_KEY, JSON.stringify(all));
  } catch {
    // Remembering the position is a convenience; ignore storage failures.
  }
}

/**
 * The one audio engine. It plays a standalone file, audio inside the EPUB, or a
 * read-aloud chapter (sentence by sentence). It lives outside any component, so playback
 * continues when the user switches tabs or reader items.
 */
class Media {
  source = $state<Source | null>(null);
  /** Sentences of the read-aloud chapter being played, in reading order. */
  overlay = $state<Par[] | null>(null);
  /** Index into `overlay` of the sentence being spoken, or -1. */
  sentence = $state(-1);
  /** Id of the reader item that owns the current audio (for "return to" in the mini bar). */
  ownerId = $state<string | null>(null);
  error = $state<string | null>(null);
  playing = $state(false);
  position = $state(0);
  duration = $state(0);
  rate = $state(1);

  /** Called when the spoken sentence changes (read-aloud only). */
  onSentence: ((par: Par | null) => void) | null = null;
  /** Called when the last sentence of a read-aloud chapter finishes. */
  onOverlayEnd: (() => void) | null = null;
  /** Called when a non-read-aloud audio item finishes. */
  onEnded: (() => void) | null = null;
  /** Called when play or pause changes. */
  onPlayingChange: ((playing: boolean) => void) | null = null;

  /** Video element. It plays audio files too, and is shown over the stage's frame for video. */
  private readonly audio = document.createElement("video");
  /**
   * Fixed-position host for the element. It stays in the page at all times, because removing
   * a media element from the page pauses it. The stage places the host over its frame.
   */
  private readonly host = document.createElement("div");
  /** Unpacking progress while a large video is being prepared. */
  preparing = $state<{ done: number; total: number } | null>(null);
  private preparingName: string | null = null;
  private loads = 0;
  private loadedEntry: string | null = null;
  private pendingSeek: number | null = null;
  private pendingExact = false;
  private lastSave = 0;
  private timer: ReturnType<typeof setInterval> | undefined;

  constructor() {
    this.audio.preload = "metadata";
    this.audio.style.width = "100%";
    this.audio.style.height = "100%";
    this.audio.style.objectFit = "contain";
    this.audio.style.background = "#000";
    // Clicking the picture plays or pauses, like most players.
    this.audio.addEventListener("click", () => this.toggle());
    this.host.style.position = "fixed";
    this.host.style.zIndex = "5";
    this.host.style.display = "none";
    this.host.appendChild(this.audio);
    document.body.appendChild(this.host);
    void listen<{ name: string; done: number; total: number }>("unpack-progress", (event) => {
      if (event.payload.name === this.preparingName) {
        this.preparing = { done: event.payload.done, total: event.payload.total };
      }
    });
    this.audio.addEventListener("loadedmetadata", () => {
      this.duration = Number.isFinite(this.audio.duration) ? this.audio.duration : 0;
      this.audio.playbackRate = this.rate;
      if (this.pendingSeek !== null) {
        const inside = this.pendingSeek < this.duration - 1;
        if (this.pendingExact || (this.pendingSeek > 0 && inside)) {
          this.audio.currentTime = this.pendingSeek;
        }
      }
      this.pendingSeek = null;
      this.pendingExact = false;
      this.syncSentence();
    });
    this.audio.addEventListener("durationchange", () => {
      this.duration = Number.isFinite(this.audio.duration) ? this.audio.duration : 0;
    });
    this.audio.addEventListener("timeupdate", () => {
      this.position = this.audio.currentTime;
      const now = Date.now();
      if (now - this.lastSave > SAVE_EVERY_MS) {
        this.lastSave = now;
        this.save();
      }
    });
    this.audio.addEventListener("play", () => this.setPlaying(true));
    this.audio.addEventListener("pause", () => {
      this.setPlaying(false);
      this.save();
    });
    this.audio.addEventListener("ended", () => {
      this.setPlaying(false);
      this.save();
      if (!this.overlay) this.onEnded?.();
    });
    this.audio.addEventListener("error", () => {
      this.setPlaying(false);
      this.error = "This audio file could not be played.";
    });
  }

  get info(): AudioInfo | null {
    return this.source?.info ?? null;
  }

  get coverUrl(): string | null {
    return this.source?.coverUrl ?? null;
  }

  /** Index of the chapter that contains the current position, or -1 if there are none. */
  get chapterIndex(): number {
    let index = -1;
    (this.info?.chapters ?? []).forEach((c, i) => {
      if (c.start_ms / 1000 <= this.position) index = i;
    });
    return index;
  }

  /** The sentence being spoken, if read-aloud is active. */
  get currentPar(): Par | null {
    return this.overlay && this.sentence >= 0 ? (this.overlay[this.sentence] ?? null) : null;
  }

  /** Plays a standalone audio or video file (File > Open). */
  async openFile(path: string): Promise<AudioInfo> {
    const info = await api.openAudio(path);
    this.setSource(
      {
        key: path,
        src: mediaUrl("audio"),
        info,
        coverUrl: info.has_cover ? mediaUrl("cover") : null,
        isVideo: isVideoPath(path),
      },
      null,
    );
    return info;
  }

  /**
   * Loads audio or video stored in the EPUB. A large compressed video is unpacked first,
   * which shows progress in `preparing`.
   */
  async openEntry(bookPath: string, name: string): Promise<AudioInfo> {
    const isVideo = isVideoPath(name);
    if (isVideo) {
      // Stop the current file first: while a new video unpacks, the old element must not keep
      // requesting its own bytes, which would unpack the old video again.
      this.unloadElement();
      await this.prepare(name);
    }
    const info = await api.openEntryAudio(name);
    this.setSource(
      {
        key: `${bookPath}::${name}`,
        src: epubUrl(name),
        info,
        coverUrl: info.has_cover ? mediaUrl("cover") : null,
        isVideo,
      },
      name,
    );
    return info;
  }

  /** Pauses the element and drops its source, so it makes no further requests. */
  private unloadElement(): void {
    this.audio.pause();
    this.audio.removeAttribute("src");
    this.audio.load();
  }

  private async prepare(name: string): Promise<void> {
    this.preparingName = name;
    this.preparing = { done: 0, total: 0 };
    try {
      await api.prepareEntry(name);
    } finally {
      this.preparing = null;
      this.preparingName = null;
    }
  }

  /** The video element. */
  get element(): HTMLVideoElement {
    return this.audio;
  }

  /** Shows the picture over `rect` (viewport coordinates), or hides it when `rect` is null. */
  placeAt(rect: DOMRect | null): void {
    if (!rect || rect.width === 0 || rect.height === 0) {
      this.host.style.display = "none";
      return;
    }
    this.host.style.display = "block";
    this.host.style.left = `${rect.left}px`;
    this.host.style.top = `${rect.top}px`;
    this.host.style.width = `${rect.width}px`;
    this.host.style.height = `${rect.height}px`;
  }

  /** Video is paused when the reader leaves it for a text page; audio keeps playing. */
  pauseIfVideo(): void {
    if (this.source?.isVideo) this.audio.pause();
  }

  /**
   * Starts read-aloud for a chapter: loads the audio of its first sentence (keeping the
   * current position if it is already that file) and tracks the sentences.
   */
  async setOverlay(bookPath: string, pars: Par[]): Promise<void> {
    if (pars.length === 0) {
      this.clearOverlay();
      return;
    }
    if (this.loadedEntry !== pars[0].audio_entry || this.source === null) {
      await this.openEntry(bookPath, pars[0].audio_entry);
      // Start the chapter at its first sentence, not at 0 of the audio file.
      this.pendingSeek = pars[0].begin_ms / 1000;
      this.pendingExact = true;
    }
    this.overlay = pars;
    this.sentence = -1;
    this.syncSentence();
  }

  /** Stops read-aloud tracking. Audio that is loaded keeps its place (mini bar). */
  clearOverlay(): void {
    this.overlay = null;
    this.sentence = -1;
  }

  /** Stops and forgets audio that came from the EPUB (called when another book opens). */
  unloadFromBook(): void {
    if (!this.source || !this.source.key.includes("::")) return;
    this.audio.pause();
    this.audio.removeAttribute("src");
    this.audio.load();
    this.source = null;
    this.ownerId = null;
    this.clearOverlay();
  }

  toggle(): void {
    if (!this.source) return;
    if (this.audio.paused) this.play();
    else this.audio.pause();
  }

  play(): void {
    if (!this.source) return;
    this.audio.play().catch((e) => (this.error = String(e)));
  }

  pause(): void {
    this.audio.pause();
  }

  seek(seconds: number): void {
    if (!this.source) return;
    const max = this.duration || seconds;
    this.audio.currentTime = Math.max(0, Math.min(seconds, max));
    this.position = this.audio.currentTime;
    this.syncSentence();
  }

  skip(delta: number): void {
    this.seek(this.position + delta);
  }

  jumpToChapter(index: number): void {
    const chapter = this.info?.chapters[index];
    if (chapter) this.seek(chapter.start_ms / 1000);
  }

  nextChapter(): void {
    this.jumpToChapter(Math.min(this.chapterIndex + 1, (this.info?.chapters.length ?? 1) - 1));
  }

  previousChapter(): void {
    const index = this.chapterIndex;
    const current = this.info?.chapters[index];
    // Within a chapter, the first press goes to its start; the next press goes one back.
    if (current && this.position - current.start_ms / 1000 > 3) {
      this.jumpToChapter(index);
    } else {
      this.jumpToChapter(Math.max(index - 1, 0));
    }
  }

  /** Jumps to a sentence (click in the text, or next/previous sentence) and keeps playing if it was. */
  async seekToPar(par: Par): Promise<void> {
    if (this.loadedEntry !== par.audio_entry && this.source) {
      // The sentence is in another audio file of the same chapter.
      this.loads++;
      this.loadedEntry = par.audio_entry;
      this.pendingSeek = par.begin_ms / 1000;
      this.pendingExact = true;
      this.audio.src = `${epubUrl(par.audio_entry)}?n=${this.loads}`;
    } else {
      this.audio.currentTime = par.begin_ms / 1000;
    }
    this.syncSentence();
  }

  nextSentence(): void {
    const next = this.overlay?.[this.sentence + 1];
    if (next) void this.seekToPar(next);
  }

  previousSentence(): void {
    const prev = this.overlay?.[Math.max(this.sentence - 1, 0)];
    if (prev) void this.seekToPar(prev);
  }

  cycleSpeed(): void {
    const index = SPEEDS.indexOf(this.rate);
    this.setRate(SPEEDS[(index + 1) % SPEEDS.length]);
  }

  setRate(rate: number): void {
    this.rate = rate;
    this.audio.playbackRate = rate;
  }

  private setSource(source: Source, entry: string | null): void {
    this.save();
    this.clearOverlay();
    this.error = null;
    this.source = source;
    this.loadedEntry = entry;
    this.position = 0;
    this.duration = 0;
    this.loads++;
    this.pendingSeek = readPositions()[source.key] ?? null;
    this.pendingExact = false;
    this.audio.src = `${source.src}?n=${this.loads}`;
  }

  /** Keeps `sentence` in step with the playback position, and runs the overlay callbacks. */
  private syncSentence(): void {
    const pars = this.overlay;
    if (!pars) return;
    const t = this.audio.currentTime * 1000;

    // The last sentence that has started (this holds the highlight through silent gaps),
    // restricted to sentences in the file being played.
    let found = -1;
    pars.forEach((p, i) => {
      if (p.audio_entry === this.loadedEntry && p.begin_ms <= t) found = i;
    });

    const current = found >= 0 ? pars[found] : null;
    // Finished this sentence and the next lives in another file: switch to it.
    if (current && t >= current.end_ms && pars[found + 1] && pars[found + 1].audio_entry !== this.loadedEntry) {
      void this.seekToPar(pars[found + 1]);
      return;
    }
    // Finished the last sentence of the chapter.
    const last = pars[pars.length - 1];
    if (last && found === pars.length - 1 && t >= last.end_ms) {
      this.audio.pause();
      this.clearOverlay();
      this.onOverlayEnd?.();
      return;
    }

    if (found !== this.sentence) {
      this.sentence = found;
      this.onSentence?.(found >= 0 ? pars[found] : null);
    }
  }

  private setPlaying(playing: boolean): void {
    this.playing = playing;
    if (playing) {
      if (!this.timer) this.timer = setInterval(() => this.tick(), TICK_MS);
    } else if (this.timer) {
      clearInterval(this.timer);
      this.timer = undefined;
    }
    this.onPlayingChange?.(playing);
  }

  private tick(): void {
    this.position = this.audio.currentTime;
    if (this.overlay) this.syncSentence();
  }

  private save(): void {
    if (!this.source || this.overlay || !this.audio.src) return;
    writePosition(this.source.key, this.audio.currentTime);
  }
}

export const media = new Media();
