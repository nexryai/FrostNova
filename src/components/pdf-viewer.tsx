import { useEffect, useRef, useState } from "react";

import { IconArrowLeft, IconChevronLeft, IconChevronRight, IconLoader2, IconMinus, IconPlus } from "@tabler/icons-react";
import type { PDFDocumentProxy, RenderTask } from "pdfjs-dist";
import { AnnotationMode, getDocument, PDFWorker } from "pdfjs-dist/legacy/build/pdf.mjs";
import workerSource from "pdfjs-dist/legacy/build/pdf.worker.min.mjs?url&inline";

import { Button } from "@/components/ui/button";
import { api, errorMessage } from "@/lib/api";

const resources = import.meta.glob<string>("/node_modules/pdfjs-dist/{cmaps,standard_fonts}/*.{bcmap,pfb,ttf}", {
    query: "?url&inline",
    import: "default",
});
const TIMEOUT_MS = 20_000;
const MAX_PIXELS = 8_000_000;
const MAX_EDGE = 4096;

type RenderSurface = { canvas: HTMLCanvasElement | null; context: CanvasRenderingContext2D | null };

// The page itself is bounded below; also cap PDF.js's temporary drawing surfaces.
class BoundedCanvasFactory {
    create(width: number, height: number) {
        const canvas = document.createElement("canvas");
        this.reset({ canvas, context: null }, width, height);
        return { canvas, context: canvas.getContext("2d") };
    }

    reset({ canvas }: RenderSurface, width: number, height: number) {
        if (!canvas || !Number.isFinite(width * height) || width < 1 || height < 1 || width > MAX_EDGE || height > MAX_EDGE || width * height > MAX_PIXELS) {
            throw new Error("PDF drawing surface exceeds the viewer limits");
        }
        canvas.width = width;
        canvas.height = height;
    }

    destroy(surface: RenderSurface) {
        if (surface.canvas) surface.canvas.width = surface.canvas.height = 0;
        surface.canvas = surface.context = null;
    }

    getNoAlphaContext(canvas: HTMLCanvasElement) {
        return canvas.getContext("2d", { alpha: false });
    }
}

// Only assets embedded at build time can be requested, regardless of PDF contents.
class EmbeddedPdfResources {
    async fetch({ kind, filename }: { kind: string; filename: string }) {
        const directory = kind === "cMapUrl" ? "cmaps" : kind === "standardFontDataUrl" ? "standard_fonts" : null;
        const load = directory && resources[`/node_modules/pdfjs-dist/${directory}/${filename}`];
        if (!load) throw new Error("PDF resource is not bundled");
        const encoded = await load();
        return Uint8Array.from(atob(encoded.slice(encoded.indexOf(",") + 1)), (byte) => byte.charCodeAt(0));
    }
}

export default function PdfViewer({ path, name, onClose }: { path: string; name: string; onClose: () => void }) {
    const [document, setDocument] = useState<PDFDocumentProxy | null>(null);
    const [error, setError] = useState<string | null>(null);
    const [requestedPage, setPage] = useState(1);
    const [zoom, setZoom] = useState(100);
    const abortRef = useRef<(message: string) => void>(() => {});

    useEffect(() => {
        setDocument(null);
        setError(null);
        let disposed = false;
        let port: Worker | undefined;
        let worker: PDFWorker | undefined;
        let task: ReturnType<typeof getDocument> | undefined;
        const dispose = () => {
            if (disposed) return;
            disposed = true;
            const terminate = () => {
                port?.terminate();
                worker?.destroy();
            };
            if (!task) {
                terminate();
                return;
            }
            // Stop a stuck worker even if it cannot acknowledge the shutdown message.
            const deadline = window.setTimeout(terminate, 500);
            void task
                .destroy()
                .catch(() => {})
                .finally(() => {
                    window.clearTimeout(deadline);
                    terminate();
                });
        };
        const fail = (message: string) => {
            if (disposed) return;
            dispose();
            setDocument(null);
            setError(message);
        };
        abortRef.current = fail;
        const timer = window.setTimeout(() => fail("Opening the PDF took too long."), TIMEOUT_MS);
        void (async () => {
            const data = await api.readPdf(path);
            if (disposed) return;
            // The bundled data URL works on WebKitGTK's local app scheme
            // and gives the worker an opaque origin. Never use PDF.js's UI-thread fallback.
            port = new Worker(workerSource, { type: "module" });
            port.addEventListener("error", () => fail("The PDF worker could not run."));
            worker = PDFWorker.create({ port });
            task = getDocument({
                data,
                worker,
                enableXfa: false,
                useWasm: false,
                useWorkerFetch: false,
                disableFontFace: true,
                useSystemFonts: false,
                stopAtErrors: true,
                maxImageSize: MAX_PIXELS,
                canvasMaxAreaInBytes: MAX_PIXELS * 4,
                cMapUrl: "embedded/",
                standardFontDataUrl: "embedded/",
                BinaryDataFactory: EmbeddedPdfResources,
                CanvasFactory: BoundedCanvasFactory,
            });
            task.onPassword = () => fail("This PDF requires a password.");
            const loaded = await task.promise;
            if (!disposed) setDocument(loaded);
        })()
            .catch((error) => fail(errorMessage(error)))
            .finally(() => window.clearTimeout(timer));
        return () => {
            window.clearTimeout(timer);
            dispose();
        };
    }, [path]);

    const count = document?.numPages ?? 0;
    const page = Math.min(requestedPage, count || 1);
    return (
        <div className="flex h-full flex-col bg-background">
            <header data-tauri-drag-region className="flex h-12 shrink-0 items-center gap-1 border-b px-2">
                <Button variant="ghost" size="icon" aria-label="Back to files" onClick={onClose}>
                    <IconArrowLeft />
                </Button>
                <span data-tauri-drag-region className="min-w-0 flex-1 truncate px-2 font-medium" title={name}>
                    {name}
                </span>
                <Button variant="ghost" size="icon" aria-label="Previous page" disabled={page <= 1 || !count} onClick={() => setPage(page - 1)}>
                    <IconChevronLeft />
                </Button>
                <span aria-live="polite" className="px-1 text-xs tabular-nums">
                    {count ? `${page} / ${count}` : "—"}
                </span>
                <Button variant="ghost" size="icon" aria-label="Next page" disabled={page >= count} onClick={() => setPage(page + 1)}>
                    <IconChevronRight />
                </Button>
                <Button variant="ghost" size="icon" aria-label="Zoom out" disabled={!count || zoom <= 50} onClick={() => setZoom(zoom - 25)}>
                    <IconMinus />
                </Button>
                <span className="px-1 text-xs tabular-nums">{zoom}%</span>
                <Button variant="ghost" size="icon" aria-label="Zoom in" disabled={!count || zoom >= 300} onClick={() => setZoom(zoom + 25)}>
                    <IconPlus />
                </Button>
            </header>
            <div className="min-h-0 flex-1 overflow-auto bg-muted/40 p-4">
                {error ? (
                    <p role="alert" className="p-4 text-center text-sm text-destructive">
                        {error}
                    </p>
                ) : document ? (
                    <PdfPage key={`${page}:${zoom}`} document={document} page={page} zoom={zoom} abortRef={abortRef} />
                ) : (
                    <IconLoader2 aria-label="Opening PDF" className="mx-auto mt-4 size-5 animate-spin text-muted-foreground" />
                )}
            </div>
        </div>
    );
}

function PdfPage({ document, page, zoom, abortRef }: { document: PDFDocumentProxy; page: number; zoom: number; abortRef: React.RefObject<(message: string) => void> }) {
    const canvasRef = useRef<HTMLCanvasElement>(null);
    const [error, setError] = useState<string | null>(null);
    useEffect(() => {
        const canvas = canvasRef.current;
        if (!canvas) return;
        let cancelled = false;
        let render: RenderTask | undefined;
        const timer = window.setTimeout(() => {
            render?.cancel();
            abortRef.current("Rendering the PDF page took too long.");
        }, TIMEOUT_MS);
        void (async () => {
            const contents = await document.getPage(page);
            if (cancelled) return;
            const { width, height } = contents.getViewport({ scale: 1 });
            if (!Number.isFinite(width * height) || width <= 0 || height <= 0) throw new Error("Invalid PDF page size");
            const scale = Math.min(zoom / 100, Math.sqrt(MAX_PIXELS / width / height), MAX_EDGE / Math.max(width, height));
            const viewport = contents.getViewport({ scale });
            canvas.width = Math.max(1, Math.floor(viewport.width));
            canvas.height = Math.max(1, Math.floor(viewport.height));
            try {
                render = contents.render({ canvas, viewport, annotationMode: AnnotationMode.DISABLE });
                await render.promise;
            } finally {
                contents.cleanup();
            }
        })()
            .catch((error) => {
                if (!cancelled) setError(errorMessage(error));
            })
            .finally(() => window.clearTimeout(timer));
        return () => {
            cancelled = true;
            window.clearTimeout(timer);
            render?.cancel();
        };
    }, [document, page, zoom, abortRef]);
    return (
        <>
            {error && (
                <p role="alert" className="p-4 text-center text-sm text-destructive">
                    {error}
                </p>
            )}
            <canvas ref={canvasRef} aria-label={`Page ${page}`} className="mx-auto bg-white shadow-sm" hidden={error !== null} />
        </>
    );
}
