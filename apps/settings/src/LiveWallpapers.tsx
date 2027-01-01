import { useEffect, useRef, useState } from "react";
import { Card, Row } from "./controls";
import {
  applyLiveWallpaper,
  cancelLiveWallpaper,
  listLiveWallpapers,
  loadLiveWallpaperSelection,
  loadWallpaperPreview,
  openLiveWallpaperSite,
  type LiveWallpaper,
  type LiveWallpaperProgress,
} from "./config";

const SITE = "https://motionbgs.com";
/** Lists of the site, in the order of `liveWallpaperCategories`. */
const LISTS = [
  "/",
  "/tag:nature/",
  "/tag:space/",
  "/tag:anime/",
  "/tag:games/",
  "/tag:car/",
  "/tag:fantasy/",
  "/tag:animal/",
  "/tag:japan/",
  "/tag:rain/",
  "/tag:technology/",
  "/tag:superhero/",
  "/tag:dark/",
];
const STEP = 9;
const TYPING_MS = 500;

const picture = ({ id, file }: LiveWallpaper) =>
  `${SITE}/i/c/364x205/media/${id}/${file}.webp`;
/** The site's own small clip; the full video is only for the desktop. */
export const clip = ({ id, file }: LiveWallpaper) =>
  `${SITE}/media/${id}/${file.replace(/(\.\d+x\d+)?\.jpg$/, "")}.960x540.mp4`;

interface LiveTexts {
  liveWallpaperTitle: string;
  liveWallpaperHint: string;
  liveWallpaperSearch: string;
  liveWallpaperCategories: readonly string[];
  liveWallpaperMore: string;
  liveWallpaperLoading: string;
  liveWallpaperEmpty: string;
  liveWallpaperError: string;
  liveWallpaperDownloading: string;
  liveWallpaperCancel: string;
  liveWallpaperSource: string;
  wallpaperApplyLabel: string;
  wallpaperApplyError: string;
  saveRetry: string;
}

export function LiveWallpapers({
  texts,
  wallpaper,
  onApplied,
}: {
  texts: LiveTexts;
  /** The desktop's picture: a change here or in the images is seen in both. */
  wallpaper: string | null;
  onApplied: (preview: string) => void;
}) {
  const [near, setNear] = useState(false);
  const [list, setList] = useState(LISTS[0]);
  const [typed, setTyped] = useState("");
  const [query, setQuery] = useState("");
  const [items, setItems] = useState<LiveWallpaper[]>([]);
  const [next, setNext] = useState<string | null>(null);
  const [shown, setShown] = useState(STEP);
  const [state, setState] = useState<"loading" | "ready" | "error">("loading");
  const [attempt, setAttempt] = useState(0);
  const [playing, setPlaying] = useState<number | null>(null);
  const [selected, setSelected] = useState<number | null>(null);
  const [pending, setPending] = useState<number | null>(null);
  const [progress, setProgress] = useState<LiveWallpaperProgress>();
  const [failed, setFailed] = useState(false);
  const place = useRef<HTMLDivElement>(null);
  const request = useRef(0);
  const busy = useRef(false);

  // The site hears from Muelle only once its gallery is about to be seen.
  useEffect(() => {
    const node = place.current;
    if (!node) return;
    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some((entry) => entry.isIntersecting)) {
          setNear(true);
          observer.disconnect();
        }
      },
      { rootMargin: "120px" },
    );
    observer.observe(node);
    return () => observer.disconnect();
  }, []);

  useEffect(() => {
    let alive = true;
    const read = () =>
      loadLiveWallpaperSelection()
        .then((id) => {
          if (alive) setSelected(id);
        })
        .catch(() => {
          /* Only the mark is missing; choosing still works. */
        });
    void read();
    window.addEventListener("focus", read);
    return () => {
      alive = false;
      window.removeEventListener("focus", read);
    };
  }, [wallpaper]);

  useEffect(() => {
    const text = typed.trim();
    if (text === query) return;
    const timer = setTimeout(() => setQuery(text), TYPING_MS);
    return () => clearTimeout(timer);
  }, [typed, query]);

  useEffect(() => {
    if (!near) return;
    const turn = ++request.current;
    setState("loading");
    setItems([]);
    setNext(null);
    setShown(STEP);
    listLiveWallpapers(query, list)
      .then((page) => {
        if (request.current !== turn) return;
        setItems(page.items);
        setNext(page.next);
        setState("ready");
      })
      .catch(() => {
        if (request.current === turn) setState("error");
      });
  }, [near, query, list, attempt]);

  const more = async () => {
    const wanted = shown + STEP;
    if (wanted <= items.length || !next) {
      setShown(wanted);
      return;
    }
    const turn = ++request.current;
    setState("loading");
    try {
      const page = await listLiveWallpapers("", next);
      if (request.current !== turn) return;
      setItems((known) => [
        ...known,
        ...page.items.filter(({ id }) => !known.some((one) => one.id === id)),
      ]);
      setNext(page.next);
      setShown(wanted);
      setState("ready");
    } catch {
      // What is already listed stays; the button tries again.
      if (request.current === turn) setState("ready");
    }
  };

  const choose = async (item: LiveWallpaper) => {
    if (busy.current) return;
    busy.current = true;
    setPending(item.id);
    setProgress(undefined);
    setFailed(false);
    try {
      await applyLiveWallpaper(item, setProgress);
      setSelected(item.id);
      const preview = await loadWallpaperPreview();
      if (preview) onApplied(preview);
    } catch (error) {
      if (String(error) !== "cancelled") setFailed(true);
    } finally {
      busy.current = false;
      setPending(null);
    }
  };

  const percent =
    progress?.total != null
      ? Math.min(100, Math.round((progress.received / progress.total) * 100))
      : undefined;

  return (
    <Card title={texts.liveWallpaperTitle}>
      <Row label={texts.liveWallpaperSource} hint={texts.liveWallpaperHint}>
        <button
          type="button"
          className="push"
          aria-label={texts.liveWallpaperSource}
          title={texts.liveWallpaperSource}
          onClick={() => void openLiveWallpaperSite()}
        >
          ↗
        </button>
      </Row>
      <div
        className="live-wallpapers"
        ref={place}
        data-spotlight-target="live-wallpapers"
      >
        <input
          type="search"
          className="live-search"
          aria-label={texts.liveWallpaperSearch}
          placeholder={texts.liveWallpaperSearch}
          maxLength={80}
          value={typed}
          onChange={(event) => setTyped(event.target.value)}
        />
        <div
          className="live-lists"
          role="group"
          aria-label={texts.liveWallpaperTitle}
        >
          {LISTS.map((path, index) => (
            <button
              type="button"
              key={path}
              aria-pressed={!typed.trim() && list === path}
              onClick={() => {
                setTyped("");
                setQuery("");
                setList(path);
              }}
            >
              {texts.liveWallpaperCategories[index]}
            </button>
          ))}
        </div>
        <div className="live-grid" aria-busy={state === "loading" || undefined}>
          {state === "loading" && !items.length
            ? LISTS.slice(0, STEP).map((path) => (
                <span
                  className="wallpaper-image live-waiting"
                  key={path}
                  aria-hidden="true"
                />
              ))
            : items.slice(0, shown).map((item) => (
                <button
                  type="button"
                  className="wallpaper-choice"
                  key={item.id}
                  data-live-wallpaper-id={item.id}
                  title={item.title}
                  aria-label={texts.wallpaperApplyLabel.replace(
                    "{name}",
                    item.title,
                  )}
                  aria-pressed={selected === item.id}
                  aria-busy={pending === item.id || undefined}
                  disabled={pending !== null}
                  onClick={() => void choose(item)}
                  onPointerEnter={() => setPlaying(item.id)}
                  onPointerLeave={() => setPlaying(null)}
                  onFocus={() => setPlaying(item.id)}
                  onBlur={() => setPlaying(null)}
                >
                  <span className="wallpaper-image">
                    <img
                      src={picture(item)}
                      width={364}
                      height={205}
                      loading="lazy"
                      decoding="async"
                      referrerPolicy="no-referrer"
                      alt=""
                    />
                    {playing === item.id ? (
                      <video
                        src={clip(item)}
                        autoPlay
                        loop
                        muted
                        playsInline
                        disablePictureInPicture
                      />
                    ) : null}
                    {item.uhd ? (
                      <span className="live-quality" aria-hidden="true">
                        4K
                      </span>
                    ) : null}
                    {pending === item.id ? (
                      <span className="wallpaper-pending" aria-hidden="true" />
                    ) : null}
                    {selected === item.id ? (
                      <span className="wallpaper-check" aria-hidden="true">
                        <svg
                          viewBox="0 0 16 16"
                          fill="none"
                          stroke="currentColor"
                          strokeWidth="2"
                        >
                          <path d="m4 8 2.5 2.5L12 5" />
                        </svg>
                      </span>
                    ) : null}
                    <span className="wallpaper-name" aria-hidden="true">
                      {item.title}
                    </span>
                  </span>
                </button>
              ))}
        </div>
        <div className="live-foot">
          {pending !== null ? (
            <>
              <span role="status">
                {texts.liveWallpaperDownloading}
                {percent === undefined ? "" : ` ${percent} %`}
              </span>
              <progress max={100} value={percent} aria-hidden="true" />
              <button
                type="button"
                className="push"
                onClick={() => void cancelLiveWallpaper()}
              >
                {texts.liveWallpaperCancel}
              </button>
            </>
          ) : failed ? (
            <span role="alert">{texts.wallpaperApplyError}</span>
          ) : state === "error" ? (
            <>
              <span role="alert">{texts.liveWallpaperError}</span>
              <button
                type="button"
                className="push"
                onClick={() => setAttempt((value) => value + 1)}
              >
                {texts.saveRetry}
              </button>
            </>
          ) : state === "ready" && !items.length ? (
            <span role="status">{texts.liveWallpaperEmpty}</span>
          ) : state === "loading" ? (
            <span role="status">{texts.liveWallpaperLoading}</span>
          ) : items.length > shown || next ? (
            <button type="button" className="push" onClick={() => void more()}>
              {texts.liveWallpaperMore}
            </button>
          ) : null}
        </div>
      </div>
    </Card>
  );
}
