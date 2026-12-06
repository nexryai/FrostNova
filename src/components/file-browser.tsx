import { Activity, Fragment, lazy, type DragEvent as ReactDragEvent, type ReactNode, Suspense, useCallback, useEffect, useEffectEvent, useMemo, useRef, useState } from "react";

import {
    IconAppWindow,
    IconArrowLeft,
    IconArrowRight,
    IconArrowUp,
    IconClipboard,
    IconCopy,
    IconDotsVertical,
    IconExternalLink,
    IconEye,
    IconFilter,
    IconFolderOpen,
    IconFolderPlus,
    IconFolderX,
    IconInfoCircle,
    IconLayoutGrid,
    IconList,
    IconLoader2,
    IconPencil,
    IconPlus,
    IconRefresh,
    IconRestore,
    IconScissors,
    IconSettings,
    IconSnowflake,
    IconStar,
    IconTerminal2,
    IconTrash,
    IconTrashX,
    IconX,
} from "@tabler/icons-react";
import { listen } from "@tauri-apps/api/event";
import { type DragDropEvent, getCurrentWebview } from "@tauri-apps/api/webview";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { toast } from "sonner";

import { FileIcon, PlaceIcon } from "@/components/file-icon";
import { FilePropertiesDialog } from "@/components/file-properties";
import MediaPage from "@/components/media-page";
import { NameDialog } from "@/components/name-dialog";
import { OpenWithDialog } from "@/components/open-with-dialog";
import PhotoViewer from "@/components/photo-viewer";
import { SettingsDialog } from "@/components/settings-dialog";
import { useSettings } from "@/components/settings-provider";
import { StorageVolumes } from "@/components/storage-volumes";
import { AlertDialog, AlertDialogAction, AlertDialogCancel, AlertDialogContent, AlertDialogDescription, AlertDialogFooter, AlertDialogHeader, AlertDialogTitle } from "@/components/ui/alert-dialog";
import { Button } from "@/components/ui/button";
import { ContextMenu, ContextMenuCheckboxItem, ContextMenuContent, ContextMenuItem, ContextMenuSeparator, ContextMenuShortcut, ContextMenuTrigger } from "@/components/ui/context-menu";
import { DropdownMenu, DropdownMenuCheckboxItem, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuShortcut, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import { Empty, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle } from "@/components/ui/empty";
import { Input } from "@/components/ui/input";
import { Progress } from "@/components/ui/progress";
import { ScrollArea } from "@/components/ui/scroll-area";
import { Separator } from "@/components/ui/separator";
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { api, baseName, type Entry, errorMessage, formatSize, type Launch, type Listing, type Progress as OperationProgress, type Place, type TextFile, TRASH } from "@/lib/api";
import { downloadGroups } from "@/lib/download-groups";
import { cn } from "@/lib/utils";

// CodeMirror and its language modes load only when a file is edited.
const TextEditor = lazy(() => import("@/components/text-editor"));
const PdfViewer = lazy(() => import("@/components/pdf-viewer"));

type History = { items: string[]; position: number };
type NameRequest = { mode: "new" } | { mode: "rename"; entry: Entry };
function isEditable(target: EventTarget | null) {
    return target instanceof HTMLElement && (target.isContentEditable || target.closest("input, textarea, select, [contenteditable='true']") !== null);
}

function parentOf(path: string) {
    const index = path.lastIndexOf("/");
    return index <= 0 ? "/" : path.slice(0, index);
}

/** Finds the directory under the pointer that accepts a drop. */
function dropPathAt(x: number, y: number) {
    const element = document.elementFromPoint(x, y)?.closest<HTMLElement>("[data-drop-path]");
    return element?.dataset.dropPath ?? null;
}

/**
 * WebKitGTK passes the drag image to GTK 3 in device pixels without their
 * scale, so GTK shows it devicePixelRatio times too large. Drag a copy of
 * the item shrunk by that factor so it appears at its real size.
 */
function setUnscaledDragImage(event: ReactDragEvent<HTMLElement>) {
    const scale = window.devicePixelRatio;
    if (!(scale > 1)) return;
    const source = event.currentTarget;
    const bounds = source.getBoundingClientRect();
    const image = source.cloneNode(true) as HTMLElement;
    // Keep the copy out of drop target and selection lookups.
    for (const name of ["data-index", "data-entry-path", "data-drop-path", "title"]) image.removeAttribute(name);
    Object.assign(image.style, {
        position: "fixed",
        top: "0",
        left: "0",
        width: `${bounds.width}px`,
        height: `${bounds.height}px`,
        zoom: String(1 / scale),
        pointerEvents: "none",
    });
    image.setAttribute("aria-hidden", "true");
    document.body.append(image);
    event.dataTransfer.setDragImage(image, (event.clientX - bounds.left) / scale, (event.clientY - bounds.top) / scale);
    // WebKit takes the snapshot after dragstart returns.
    setTimeout(() => image.remove(), 0);
}

function operationPercent(progress: OperationProgress) {
    const [done, total] = progress.totalBytes > 0 ? [progress.doneBytes, progress.totalBytes] : [progress.doneItems, progress.totalItems];
    return total > 0 ? Math.min(100, (100 * done) / total) : 0;
}

function operationStatus(progress: OperationProgress) {
    const items = `${progress.doneItems} / ${progress.totalItems} items`;
    if (progress.totalBytes === 0) return items;
    return `${formatSize(progress.doneBytes)} / ${formatSize(progress.totalBytes)} · ${items} · ${Math.floor(operationPercent(progress))}%`;
}

function operationSpeed(progress: OperationProgress) {
    if (progress.copiedBytesPerSecond !== null) return `${formatSize(Math.round(progress.copiedBytesPerSecond))}/s`;
    const rate = progress.itemsPerSecond;
    return rate > 0 ? `${rate.toFixed(rate < 10 ? 1 : 0)} items/s` : null;
}

function IconButton({ label, onClick, disabled, pressed, children }: { label: string; onClick: () => void; disabled?: boolean; pressed?: boolean; children: ReactNode }) {
    return (
        <Tooltip>
            <TooltipTrigger render={<Button variant="ghost" size="icon" aria-label={label} aria-pressed={pressed} disabled={disabled} onClick={onClick} className={cn(pressed && "bg-muted")} />}>{children}</TooltipTrigger>
            <TooltipContent>{label}</TooltipContent>
        </Tooltip>
    );
}

type Clipboard = { paths: string[]; cut: boolean; id: string } | null;
type Tab = { id: number; launch: Launch; path: string };
type EditorClose = { id: number; target: "tab" | "window" };

export default function FileBrowser({ launch }: { launch: Launch }) {
    const [tabs, setTabs] = useState<Tab[]>([{ id: 0, launch, path: launch.directory }]);
    const [active, setActive] = useState(0);
    const nextId = useRef(1);
    const [clipboard, setClipboard] = useState<Clipboard>(null);
    useEffect(() => {
        const subscription = listen<string>("file-clipboard-lost", ({ payload }) => setClipboard((current) => (current?.id === payload ? null : current)));
        return () => {
            void subscription.then((unlisten) => unlisten());
        };
    }, []);
    const dirtyTabs = useRef(new Set<number>());
    const [editorClose, setEditorClose] = useState<EditorClose | null>(null);
    const cancelEditorClose = useCallback(() => setEditorClose(null), []);
    const markDirty = useCallback((id: number, dirty: boolean) => {
        if (dirty) dirtyTabs.current.add(id);
        else dirtyTabs.current.delete(id);
    }, []);
    useEffect(() => {
        let disposed = false;
        let unlisten: (() => void) | undefined;
        getCurrentWindow()
            .onCloseRequested((event) => {
                const id = dirtyTabs.current.values().next().value;
                if (id === undefined) return;
                event.preventDefault();
                setActive(id);
                setEditorClose({ id, target: "window" });
            })
            .then((stop) => {
                if (disposed) stop();
                else unlisten = stop;
            })
            .catch(console.error);
        return () => {
            disposed = true;
            unlisten?.();
        };
    }, []);
    const openTab = (path: string) => {
        const id = nextId.current++;
        setTabs((tabs) => [...tabs, { id, launch: { directory: path, file: null }, path }]);
        setActive(id);
    };
    const closeTab = (id: number, confirmed = false) => {
        if (tabs.length === 1) return void getCurrentWindow().close();
        if (!confirmed && dirtyTabs.current.has(id)) {
            setActive(id);
            setEditorClose({ id, target: "tab" });
            return;
        }
        const index = tabs.findIndex((tab) => tab.id === id);
        if (id === active) setActive((tabs[index + 1] ?? tabs[index - 1]).id);
        setTabs((tabs) => tabs.filter((tab) => tab.id !== id));
    };
    const navigate = useCallback((id: number, path: string) => {
        setTabs((tabs) => tabs.map((tab) => (tab.id === id ? { ...tab, path } : tab)));
    }, []);
    const tabBar = (
        <nav aria-label="Directory tabs" className="flex shrink-0 items-center gap-1 overflow-x-auto border-b px-2 py-1">
            {tabs.map((tab) => (
                <div key={tab.id} className={cn("flex items-center rounded-md", tab.id === active && "bg-muted")}>
                    <Button variant="ghost" size="sm" title={tab.path} aria-current={tab.id === active ? "page" : undefined} onClick={() => setActive(tab.id)}>
                        <span className="max-w-40 truncate">{tab.path === TRASH ? "Trash" : baseName(tab.path)}</span>
                    </Button>
                    {tabs.length > 1 && (
                        <Button variant="ghost" size="icon-xs" aria-label={`Close tab ${tab.path}`} onClick={() => closeTab(tab.id)}>
                            <IconX />
                        </Button>
                    )}
                </div>
            ))}
            <IconButton label="New tab (Ctrl+T)" onClick={() => openTab(tabs.find((tab) => tab.id === active)?.path ?? launch.directory)}>
                <IconPlus />
            </IconButton>
        </nav>
    );
    return tabs.map((tab) => (
        <Activity key={tab.id} mode={tab.id === active ? "visible" : "hidden"}>
            <BrowserTab tab={tab} navigate={navigate} tabBar={tabBar} openTab={openTab} closeTab={(confirmed) => closeTab(tab.id, confirmed)} clipboard={clipboard} setClipboard={setClipboard} editorClose={editorClose?.id === tab.id ? editorClose : null} cancelEditorClose={cancelEditorClose} markDirty={markDirty} />
        </Activity>
    ));
}

function BrowserTab({
    tab,
    navigate,
    tabBar,
    openTab,
    closeTab,
    clipboard,
    setClipboard,
    editorClose,
    cancelEditorClose,
    markDirty,
}: {
    tab: Tab;
    navigate: (id: number, path: string) => void;
    tabBar: ReactNode;
    openTab: (path: string) => void;
    closeTab: (confirmed?: boolean) => void;
    clipboard: Clipboard;
    setClipboard: (value: Clipboard) => void;
    editorClose: EditorClose | null;
    cancelEditorClose: () => void;
    markDirty: (id: number, dirty: boolean) => void;
}) {
    const { launch } = tab;
    const { settings, update } = useSettings();
    const [history, setHistory] = useState<History>({
        items: [launch.directory],
        position: 0,
    });
    const current = history.items[history.position];
    const [listing, setListing] = useState<Listing | null>(null);
    const [loadError, setLoadError] = useState<string | null>(null);
    const [places, setPlaces] = useState<Place[]>([]);
    const [location, setLocation] = useState(launch.directory);
    const [selection, setSelection] = useState(new Set<string>());
    const focus = useRef<string | null>(null);
    const anchor = useRef<string | null>(null);
    const setSelected = useCallback((path: string | null) => {
        anchor.current = focus.current = path;
        setSelection(new Set(path ? [path] : []));
    }, []);
    const [filterOpen, setFilterOpen] = useState(false);
    const [filter, setFilter] = useState("");
    const [busy, setBusy] = useState<string | null>(null);
    const [progress, setProgress] = useState<OperationProgress | null>(null);
    const [emptyTrashOpen, setEmptyTrashOpen] = useState(false);
    const [notice, setNotice] = useState<string | null>(null);
    const [viewer, setViewer] = useState<Entry | null>(null);
    const [nameRequest, setNameRequest] = useState<NameRequest | null>(null);
    const [trashTarget, setTrashTarget] = useState<Entry[] | null>(null);
    const [deleteTarget, setDeleteTarget] = useState<Entry[] | null>(null);
    const [openWithTarget, setOpenWithTarget] = useState<Entry | null>(null);
    const [editing, setEditing] = useState<{
        entry: Entry;
        file: TextFile;
    } | null>(null);
    const [pdf, setPdf] = useState<Entry | null>(null);
    const [settingsOpen, setSettingsOpen] = useState(false);
    const [menuEntry, setMenuEntry] = useState<Entry | null>(null);
    const dragged = useRef<Entry[]>([]);
    const copyDrop = useRef(false);
    const [dropTarget, setDropTarget] = useState<string | null>(null);

    const locationRef = useRef<HTMLInputElement>(null);
    const filterRef = useRef<HTMLInputElement>(null);
    const [propertiesTarget, setPropertiesTarget] = useState<Entry | null>(null);
    const itemsRef = useRef<HTMLDivElement>(null);
    const marquee = useRef<{ x: number; y: number; base: Set<string>; toggle: boolean; viewport: HTMLElement; scrollTop: number } | null>(null);
    const [rectangle, setRectangle] = useState<DOMRect | null>(null);
    const currentRef = useRef(current);
    useEffect(() => {
        currentRef.current = current;
    }, [current]);

    const entries = useMemo(() => listing?.entries ?? [], [listing]);
    const filtered = useMemo(() => {
        const needle = filter.toLowerCase();
        return needle ? entries.filter((entry) => entry.name.toLowerCase().includes(needle)) : entries;
    }, [entries, filter]);
    const inTrash = listing?.trash ?? false;
    const showDownloadGroups = (listing?.downloads || inTrash) ?? false;
    const groups = useMemo(() => (showDownloadGroups ? downloadGroups(filtered) : null), [filtered, showDownloadGroups]);
    const visible = filtered;
    const selectedEntries = visible.filter((entry) => selection.has(entry.path));
    const canTrashSelection = selectedEntries.length > 0 && selectedEntries.every((entry) => entry.canTrash);
    const selectedEntry = selectedEntries.length === 1 ? selectedEntries[0] : null;
    const selectItem = (path: string, ctrl: boolean, shift: boolean) => {
        const from = visible.findIndex((entry) => entry.path === anchor.current);
        if (shift && from >= 0) {
            const to = visible.findIndex((entry) => entry.path === path);
            const range = visible.slice(Math.min(from, to), Math.max(from, to) + 1);
            setSelection(new Set([...(ctrl ? selection : []), ...range.map((entry) => entry.path)]));
        } else if (ctrl) {
            const next = new Set(selection);
            if (!next.delete(path)) next.add(path);
            setSelection(next);
            anchor.current = path;
        } else setSelected(path);
        focus.current = path;
    };
    const photos = useMemo(() => entries.filter((entry) => entry.kind === "photo"), [entries]);
    const tracks = useMemo(() => entries.filter((entry) => entry.kind === "audio"), [entries]);
    const request = useRef(0);

    const show = useCallback(
        async (path: string, hidden = settings.showHidden) => {
            const id = ++request.current;
            let next: Listing;
            try {
                next = await api.listDirectory(path, hidden);
            } catch (error) {
                if (request.current !== id) return null;
                throw error;
            }
            if (request.current !== id) return null;
            setListing(next);
            setLoadError(null);
            setLocation(next.path);
            navigate(tab.id, next.path);
            return next;
        },
        [settings.showHidden, navigate, tab.id],
    );

    const reload = useCallback(
        () =>
            show(currentRef.current).catch((error) => {
                setListing(null);
                setLoadError(errorMessage(error));
            }),
        [show],
    );

    const visit = useCallback(
        async (path: string) => {
            try {
                const next = await show(path);
                if (!next) return null;
                setHistory((history) => {
                    const items = history.items.slice(0, history.position + 1);
                    if (items.at(-1) !== next.path) items.push(next.path);
                    return { items, position: items.length - 1 };
                });
                setSelected(null);
                setFilter("");
                setViewer(null);
                setNotice(null);
                return next;
            } catch (error) {
                toast.error(errorMessage(error));
                return null;
            }
        },
        [show, setSelected],
    );

    const step = async (delta: number) => {
        const position = history.position + delta;
        if (position < 0 || position >= history.items.length) return;
        try {
            if (!(await show(history.items[position]))) return;
            setHistory({ ...history, position });
            setSelected(null);
            setViewer(null);
        } catch (error) {
            toast.error(errorMessage(error));
        }
    };

    const goParent = () => {
        if (listing?.parent) void visit(listing.parent);
    };

    const transfer = async (sources: string[], directory: string, cut: boolean, drop: boolean, clearClipboard = false) => {
        if (busy || sources.length === 0) return;
        setBusy(cut ? "Moving…" : "Copying…");
        try {
            const failures = await api.transferEntries(sources, directory, cut, drop, setProgress);
            if (failures.length > 0) {
                toast.error(cut ? "Some items were not moved" : "Some items were not copied", {
                    description: failures.join("\n"),
                });
            } else if (clearClipboard && clipboard) {
                await api.clearFileClipboard(clipboard.id);
                setNotice(null);
            }
        } catch (error) {
            toast.error(errorMessage(error));
        } finally {
            setBusy(null);
            setProgress(null);
            void reload();
        }
    };

    const extract = async (entry: Entry) => {
        if (busy) return;
        setBusy("Extracting…");
        try {
            await api.extractArchive(entry.path, currentRef.current);
        } catch (error) {
            toast.error("Extraction failed", { description: errorMessage(error) });
        } finally {
            setBusy(null);
            void reload();
        }
    };

    const activate = (entry: Entry) => {
        if (entry.directory) {
            void visit(entry.path);
        } else if (entry.kind === "archive") {
            void extract(entry);
        } else if (entry.kind === "pdf") {
            setSelected(entry.path);
            setPdf(entry);
        } else if (entry.kind) {
            setSelected(entry.path);
            setViewer(entry);
        } else {
            void openFile(entry, false);
        }
    };

    /**
     * Opens text in the built-in editor and other files in their default
     * application. With `editorOnly`, other files are reported instead.
     */
    const openFile = async (entry: Entry, editorOnly: boolean) => {
        let file: TextFile | null;
        try {
            file = await api.readText(entry.path);
        } catch (error) {
            toast.error(errorMessage(error));
            return;
        }
        if (file) {
            setSelected(entry.path);
            setEditing({ entry, file });
        } else if (editorOnly) {
            toast.error("This file is not UTF-8 text or is larger than 8 MiB");
        } else {
            api.openExternal(entry.path).catch((error) => toast.error(errorMessage(error)));
        }
    };

    const openLocation = async () => {
        if (location.trim() === TRASH) {
            await visit(TRASH);
            return;
        }
        try {
            const resolved = await api.resolveLocation(location, current);
            if (resolved.directory) {
                await visit(resolved.path);
                return;
            }
            const next = await visit(parentOf(resolved.path));
            const entry = next?.entries.find((entry) => entry.path === resolved.path);
            if (entry) activate(entry);
        } catch (error) {
            toast.error(errorMessage(error));
        }
    };

    const stage = async (cut: boolean) => {
        if (!selectedEntries.length || busy || inTrash) return;
        const paths = selectedEntries.map((entry) => entry.path);
        const id = crypto.randomUUID();
        setClipboard({ paths, cut, id });
        try {
            await api.copyFiles(paths, cut, id);
            setNotice(`Ready to ${cut ? "move" : "copy"} ${paths.length} items`);
        } catch (error) {
            setClipboard(null);
            toast.error(errorMessage(error));
        }
    };

    const paste = () => {
        if (!clipboard || inTrash) return;
        void transfer(clipboard.paths, current, clipboard.cut, false, clipboard.cut);
    };

    const toggleHidden = () => update({ showHidden: !settings.showHidden });

    // Reload when hidden files are toggled here or in the settings dialog.
    const shownHidden = useRef(settings.showHidden);
    const reloadForHidden = useEffectEvent(() => void reload());
    useEffect(() => {
        if (shownHidden.current === settings.showHidden) return;
        shownHidden.current = settings.showHidden;
        reloadForHidden();
    }, [settings.showHidden]);

    const trashUnavailable = () => toast.error("The Trash is unavailable for these items", { description: "Only items on the same filesystem as the Trash can be moved there." });

    const remove = async (targets: Entry[], permanently: boolean) => {
        if (busy || targets.length === 0) return;
        if (!permanently && targets.some((entry) => !entry.canTrash)) {
            trashUnavailable();
            return;
        }
        setBusy(permanently ? "Deleting…" : "Moving to Trash…");
        let failures: string[] = [];
        try {
            failures = await api.deleteEntries(
                targets.map((entry) => entry.path),
                permanently,
                setProgress,
            );
        } catch (error) {
            failures = targets.map((entry) => `${baseName(entry.path)}: ${errorMessage(error)}`);
        } finally {
            setBusy(null);
            setProgress(null);
        }
        if (failures.length > 0) {
            toast.error(permanently ? "Some items were not deleted" : "Some items were not moved to the Trash", { description: failures.join("\n") });
        }
        const failed = (entry: Entry) => failures.some((failure) => failure.startsWith(`${baseName(entry.path)}: `));
        const removed = new Set(targets.filter((entry) => !failed(entry)).map((entry) => entry.path));
        if (viewer && removed.has(viewer.path)) {
            const list = viewer.kind === "photo" ? photos : tracks;
            const index = list.findIndex((item) => item.path === viewer.path);
            const next = viewer.kind === "video" ? undefined : [...list.slice(index + 1), ...list.slice(0, Math.max(0, index)).reverse()].find((item) => !removed.has(item.path));
            setViewer(next ?? null);
        }
        if (clipboard?.paths.some((path) => removed.has(path))) await api.clearFileClipboard(clipboard.id);
        void reload();
    };

    const runTrashAction = async (label: string, action: () => Promise<string[]>, failureTitle: string) => {
        if (busy) return;
        setBusy(label);
        try {
            const failures = await action();
            if (failures.length > 0) toast.error(failureTitle, { description: failures.join("\n") });
        } catch (error) {
            toast.error(errorMessage(error));
        } finally {
            setBusy(null);
            setProgress(null);
            void reload();
        }
    };
    const restore = (targets: Entry[]) => void runTrashAction("Restoring…", () => api.restoreTrash(targets.map((entry) => entry.path)), "Some items were not restored");
    const emptyTrash = () => void runTrashAction("Emptying Trash…", () => api.emptyTrash(setProgress), "Some items were not deleted");

    const stepPhoto = (delta: number) => {
        const index = photos.findIndex((photo) => photo.path === viewer?.path);
        const next = index < 0 ? undefined : photos[index + delta];
        if (next) {
            setViewer(next);
            setSelected(next.path);
        }
    };

    const moveSelection = (key: string, shift: boolean, ctrl: boolean) => {
        if (visible.length === 0) return;
        let columns = 1;
        if (settings.view === "grid" && itemsRef.current) {
            columns = getComputedStyle(itemsRef.current).gridTemplateColumns.split(" ").filter(Boolean).length;
        }
        const index = visible.findIndex((entry) => entry.path === focus.current);
        const delta = {
            ArrowLeft: -1,
            ArrowRight: 1,
            ArrowUp: -columns,
            ArrowDown: columns,
            Home: -Infinity,
            End: Infinity,
        }[key];
        if (delta === undefined) return;
        // Without a selection, moving forward starts before the first item and
        // moving back starts after the last, so End selects the last item.
        const start = index >= 0 ? index : delta > 0 ? -1 : visible.length;
        let next = Math.max(0, Math.min(visible.length - 1, start + delta));
        if (groups && settings.view === "grid" && index >= 0 && (key === "ArrowUp" || key === "ArrowDown") && itemsRef.current) {
            const items = Array.from(itemsRef.current.querySelectorAll<HTMLElement>("[data-index]"));
            const origin = items[index];
            if (origin) {
                const direction = key === "ArrowUp" ? -1 : 1;
                next = index;
                for (let candidate = index + direction; candidate >= 0 && candidate < items.length; candidate += direction) {
                    const item = items[candidate];
                    if (item.offsetTop === origin.offsetTop) continue;
                    if (next !== index && item.offsetTop !== items[next].offsetTop) break;
                    if (next === index || Math.abs(item.offsetLeft - origin.offsetLeft) < Math.abs(items[next].offsetLeft - origin.offsetLeft)) next = candidate;
                }
            }
        }
        const entry = visible[next];
        selectItem(entry.path, ctrl && shift, shift);
        itemsRef.current?.querySelector(`[data-index="${next}"]`)?.scrollIntoView({ block: "nearest" });
    };

    const cancelDrag = () => {
        dragged.current = [];
        marquee.current = null;
        setRectangle(null);
        setDropTarget(null);
    };

    // Keyboard shortcuts for the whole window.
    const handleKey = useEffectEvent((event: KeyboardEvent) => {
        if (editing || nameRequest || trashTarget || deleteTarget || openWithTarget || propertiesTarget || settingsOpen || document.querySelector('[role="alertdialog"][data-open], [role="dialog"][data-open]')) {
            return;
        }
        const key = event.key.length === 1 ? event.key.toLowerCase() : event.key;
        const ctrl = event.ctrlKey && !event.altKey && !event.metaKey;
        const editable = isEditable(event.target);

        if (pdf) {
            if (key === "Escape" || (event.altKey && key === "ArrowLeft")) setPdf(null);
            else if (ctrl && key === "w") closeTab();
            else if (ctrl && key === "t") openTab(current);
            else if (ctrl && key === "q") void getCurrentWindow().close();
            else return;
            event.preventDefault();
            return;
        }
        if (key === "Escape") {
            if (marquee.current || dragged.current.length) cancelDrag();
            else if (viewer) setViewer(null);
            else if (editable) {
                setLocation(current);
                (event.target as HTMLElement).blur();
            } else if (filterOpen || filter) {
                setFilter("");
                setFilterOpen(false);
            } else setSelected(null);
            return;
        }
        if (event.altKey && !event.ctrlKey) {
            if (key === "ArrowLeft") void step(-1);
            else if (key === "ArrowRight") void step(1);
            else if (key === "ArrowUp") goParent();
            else return;
            event.preventDefault();
            return;
        }
        if (ctrl && (key === "w" || key === "q")) {
            event.preventDefault();
            if (key === "w") closeTab();
            else void getCurrentWindow().close();
            return;
        }
        if (viewer) return;
        if (ctrl && key === "t") {
            event.preventDefault();
            openTab(current);
        } else if (ctrl && key === ",") {
            event.preventDefault();
            setSettingsOpen(true);
        } else if (ctrl && key === "l") {
            event.preventDefault();
            locationRef.current?.focus();
            locationRef.current?.select();
        } else if (ctrl && key === "f") {
            event.preventDefault();
            setFilterOpen(true);
            requestAnimationFrame(() => filterRef.current?.focus());
        } else if (ctrl && key === "h") {
            event.preventDefault();
            toggleHidden();
        } else if (key === "F5" || (ctrl && key === "r")) {
            event.preventDefault();
            void reload();
        } else if (editable) {
            return;
        } else if (ctrl && key === "a") {
            event.preventDefault();
            setSelection(new Set(visible.map((entry) => entry.path)));
            anchor.current = visible[0]?.path ?? null;
            focus.current = visible.at(-1)?.path ?? null;
        } else if (ctrl && event.shiftKey && key === "n") {
            event.preventDefault();
            if (!inTrash) setNameRequest({ mode: "new" });
        } else if (ctrl && key === "c") {
            event.preventDefault();
            stage(false);
        } else if (ctrl && key === "x") {
            event.preventDefault();
            stage(true);
        } else if (ctrl && key === "v") {
            paste();
        } else if (key === "F2" && selectedEntry && !inTrash) {
            setNameRequest({ mode: "rename", entry: selectedEntry });
        } else if (key === "ContextMenu" || (key === "F10" && event.shiftKey && !event.ctrlKey)) {
            // Open the context menu of the selection, or of the directory.
            event.preventDefault();
            const target = (focus.current && itemsRef.current?.querySelector<HTMLElement>(`[data-entry-path="${CSS.escape(focus.current)}"]`)) || itemsRef.current;
            if (target) {
                const bounds = target.getBoundingClientRect();
                target.dispatchEvent(
                    new MouseEvent("contextmenu", {
                        bubbles: true,
                        cancelable: true,
                        button: 2,
                        clientX: bounds.left + Math.min(bounds.width / 2, 48),
                        clientY: bounds.top + Math.min(bounds.height / 2, 48),
                    }),
                );
            }
        } else if (key === "Delete" && selectedEntries.length) {
            if (event.shiftKey || inTrash) setDeleteTarget(selectedEntries);
            else if (canTrashSelection) setTrashTarget(selectedEntries);
            else trashUnavailable();
        } else if (key === "Enter" && selectedEntry) {
            activate(selectedEntry);
        } else if (key === "Backspace") {
            goParent();
        } else if (["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", "Home", "End"].includes(key)) {
            event.preventDefault();
            moveSelection(key, event.shiftKey, event.ctrlKey);
        }
    });

    const handlePointerMove = useEffectEvent((event: PointerEvent) => {
        const area = marquee.current;
        if (area) {
            const bounds = area.viewport.getBoundingClientRect();
            const y = Math.max(bounds.top, Math.min(event.clientY, bounds.bottom));
            const x = Math.max(bounds.left, Math.min(event.clientX, bounds.right));
            area.viewport.scrollTop += event.clientY - y;
            const startY = area.y + area.scrollTop - area.viewport.scrollTop;
            const rect = new DOMRect(Math.min(x, area.x), Math.min(y, startY), Math.abs(x - area.x), Math.abs(y - startY));
            const next = new Set(area.base);
            let first: string | null = null;
            for (const item of itemsRef.current?.querySelectorAll<HTMLElement>("[data-entry-path]") ?? []) {
                const box = item.getBoundingClientRect();
                if (box.left >= rect.right || box.right <= rect.left || box.top >= rect.bottom || box.bottom <= rect.top) continue;
                const path = item.dataset.entryPath;
                if (!path) continue;
                first ??= path;
                if (!area.toggle || !next.delete(path)) next.add(path);
            }
            focus.current = first;
            if (!area.base.size) anchor.current = first;
            setSelection(next);
            setRectangle(new DOMRect(rect.x, Math.max(bounds.top, rect.y), rect.width, Math.max(0, rect.bottom - Math.max(bounds.top, rect.y))));
        }
    });

    const handlePointerUp = useEffectEvent(() => {
        if (marquee.current) cancelDrag();
    });

    const handleExternalDrop = useEffectEvent((payload: DragDropEvent) => {
        if (viewer || editing || pdf || nameRequest || trashTarget || deleteTarget || openWithTarget || propertiesTarget || settingsOpen || document.querySelector('[role="alertdialog"][data-open], [role="dialog"][data-open]')) {
            return;
        }
        if (payload.type === "leave") {
            setDropTarget(null);
            return;
        }
        // WebKitGTK reports widget coordinates, which match CSS pixels.
        const { x, y } = payload.position;
        const target = dropPathAt(x, y);
        if (payload.type === "drop") {
            setDropTarget(null);
            const internal = dragged.current.length > 0 && dragged.current.length === payload.paths.length && dragged.current.every((entry, index) => entry.path === payload.paths[index]);
            if (internal && target === TRASH) void remove(dragged.current, false);
            else if (target && target !== TRASH) void transfer(payload.paths, target, internal && !copyDrop.current, true);
        } else {
            const canDropInTrash = dragged.current.length > 0 && dragged.current.every((entry) => entry.canTrash);
            setDropTarget(target === TRASH && !canDropInTrash ? null : target);
        }
    });

    const launched = useRef(false);
    const openLaunchFile = useEffectEvent((first: Listing) => {
        if (launched.current) return;
        launched.current = true;
        const entry = first.entries.find((entry) => entry.path === launch.file);
        if (entry) activate(entry);
    });

    // biome-ignore lint/correctness/useExhaustiveDependencies: The initial directory loads once; later loads come from navigation.
    useEffect(() => {
        api.places()
            .then((places) => setPlaces(places))
            .catch((error) => toast.error(errorMessage(error)));
        void reload().then((first) => {
            if (first) openLaunchFile(first);
        });
    }, []);

    useEffect(() => {
        const onKey = (event: KeyboardEvent) => handleKey(event);
        const onMove = (event: PointerEvent) => handlePointerMove(event);
        const onUp = () => handlePointerUp();
        window.addEventListener("keydown", onKey);
        window.addEventListener("pointermove", onMove);
        window.addEventListener("pointerup", onUp);
        window.addEventListener("pointercancel", onUp);
        let unlisten: (() => void) | undefined;
        let disposed = false;
        getCurrentWebview()
            .onDragDropEvent((event) => handleExternalDrop(event.payload))
            .then((stop) => {
                if (disposed) stop();
                else unlisten = stop;
            })
            .catch((error) => console.error("File drops are unavailable:", error));
        return () => {
            disposed = true;
            unlisten?.();
            window.removeEventListener("keydown", onKey);
            window.removeEventListener("pointermove", onMove);
            window.removeEventListener("pointerup", onUp);
            window.removeEventListener("pointercancel", onUp);
        };
    }, []);

    const startDrag = (event: ReactDragEvent<HTMLElement>, entry: Entry) => {
        setUnscaledDragImage(event);
        dragged.current = selection.has(entry.path) ? selectedEntries : [entry];
        if (!selection.has(entry.path)) setSelected(entry.path);
        // Terminals accepting plain text receive one shell argument per path.
        const argumentsText = dragged.current.map(({ path }) => `'${path.replaceAll("'", "'\\''")}'`).join(" ");
        copyDrop.current = event.ctrlKey;
        event.dataTransfer.setData("text/plain", argumentsText);
        const uris = dragged.current.map(({ path }) => `file://${path.split("/").map(encodeURIComponent).join("/")}`);
        event.dataTransfer.setData("text/uri-list", uris.join("\r\n"));
        event.dataTransfer.effectAllowed = "copyMove";
    };

    const nameDialog = nameRequest && (
        <NameDialog
            title={nameRequest.mode === "new" ? "New Directory" : "Rename"}
            description={nameRequest.mode === "new" ? `Create a directory in ${baseName(current)}.` : `Enter a new name for “${nameRequest.entry.name}”.`}
            action={nameRequest.mode === "new" ? "Create" : "Rename"}
            initial={nameRequest.mode === "new" ? "" : nameRequest.entry.name}
            onSubmit={async (name) => {
                if (nameRequest.mode === "new") {
                    await api.createFolder(current, name);
                } else {
                    await api.renameEntry(nameRequest.entry.path, name);
                }
                await reload();
                setSelected(`${current === "/" ? "" : current}/${name}`);
            }}
            onClose={() => setNameRequest(null)}
        />
    );

    const trashDialog = (
        <AlertDialog open={trashTarget !== null} onOpenChange={(open) => !open && setTrashTarget(null)}>
            <AlertDialogContent>
                <AlertDialogHeader>
                    <AlertDialogTitle>Move {trashTarget?.length === 1 ? `“${trashTarget[0].name}”` : `${trashTarget?.length} items`} to Trash?</AlertDialogTitle>
                    <AlertDialogDescription>You can restore these items from the Trash later.</AlertDialogDescription>
                </AlertDialogHeader>
                <AlertDialogFooter>
                    <AlertDialogCancel autoFocus>Cancel</AlertDialogCancel>
                    <AlertDialogAction
                        variant="destructive"
                        onClick={() => {
                            const target = trashTarget;
                            setTrashTarget(null);
                            if (target) void remove(target, false);
                        }}
                    >
                        Move to Trash
                    </AlertDialogAction>
                </AlertDialogFooter>
            </AlertDialogContent>
        </AlertDialog>
    );

    const deleteDialog = (
        <AlertDialog open={deleteTarget !== null} onOpenChange={(open) => !open && setDeleteTarget(null)}>
            <AlertDialogContent>
                <AlertDialogHeader>
                    <AlertDialogTitle>Permanently delete {deleteTarget?.length === 1 ? `“${deleteTarget[0].name}”` : `${deleteTarget?.length} items`}?</AlertDialogTitle>
                    <AlertDialogDescription>
                        {deleteTarget?.some((entry) => entry.directory) ? "Selected directories and their contents will be deleted. " : ""}
                        This cannot be undone.
                    </AlertDialogDescription>
                </AlertDialogHeader>
                <AlertDialogFooter>
                    <AlertDialogCancel autoFocus>Cancel</AlertDialogCancel>
                    <AlertDialogAction
                        variant="destructive"
                        onClick={() => {
                            const target = deleteTarget;
                            setDeleteTarget(null);
                            if (target) void remove(target, true);
                        }}
                    >
                        Delete Permanently
                    </AlertDialogAction>
                </AlertDialogFooter>
            </AlertDialogContent>
        </AlertDialog>
    );

    const openWithDialog = openWithTarget && (
        <OpenWithDialog
            entry={openWithTarget}
            builtInLabel={openWithTarget.directory ? undefined : openWithTarget.kind === "photo" ? "Photo Viewer" : openWithTarget.kind === "audio" || openWithTarget.kind === "video" ? "Media Player" : openWithTarget.kind === "archive" ? "Extract Here" : openWithTarget.kind === "pdf" ? "PDF Viewer" : "Text Editor"}
            onBuiltIn={
                openWithTarget.directory
                    ? undefined
                    : () => {
                          const target = openWithTarget;
                          if (target.kind) activate(target);
                          else void openFile(target, true);
                      }
            }
            onClose={() => setOpenWithTarget(null)}
        />
    );

    const dialogs = (
        <>
            {nameDialog}
            {trashDialog}
            <AlertDialog open={emptyTrashOpen} onOpenChange={setEmptyTrashOpen}>
                <AlertDialogContent>
                    <AlertDialogHeader>
                        <AlertDialogTitle>Empty the Trash?</AlertDialogTitle>
                        <AlertDialogDescription>All items in the Trash will be deleted permanently. This cannot be undone.</AlertDialogDescription>
                    </AlertDialogHeader>
                    <AlertDialogFooter>
                        <AlertDialogCancel autoFocus>Cancel</AlertDialogCancel>
                        <AlertDialogAction
                            variant="destructive"
                            onClick={() => {
                                setEmptyTrashOpen(false);
                                emptyTrash();
                            }}
                        >
                            Empty Trash
                        </AlertDialogAction>
                    </AlertDialogFooter>
                </AlertDialogContent>
            </AlertDialog>
            {deleteDialog}
            {openWithDialog}
            {propertiesTarget && <FilePropertiesDialog entry={propertiesTarget} onClose={() => setPropertiesTarget(null)} />}
            {settingsOpen && <SettingsDialog onClose={() => setSettingsOpen(false)} />}
        </>
    );

    const documentView = (editing || pdf) && (
        <div className="min-h-0 flex-1">
            <Suspense
                fallback={
                    <div className="flex h-full items-center justify-center bg-background">
                        <IconLoader2 className="size-5 animate-spin text-muted-foreground" />
                    </div>
                }
            >
                {pdf ? (
                    <PdfViewer key={pdf.path} path={pdf.path} name={pdf.name} onClose={() => setPdf(null)} />
                ) : (
                    editing && (
                        <TextEditor
                            key={editing.entry.path}
                            entry={editing.entry}
                            file={editing.file}
                            onDirtyChange={(dirty) => markDirty(tab.id, dirty)}
                            closeRequest={editorClose}
                            onCancelClose={cancelEditorClose}
                            onCloseTab={() => closeTab()}
                            onNewTab={() => openTab(current)}
                            onClose={() => {
                                setEditing(null);
                                void reload();
                            }}
                            onConfirmClose={(target) => {
                                cancelEditorClose();
                                markDirty(tab.id, false);
                                if (target === "tab") closeTab(true);
                                else {
                                    setEditing(null);
                                    void getCurrentWindow().close();
                                }
                            }}
                            onOpenWith={() => setOpenWithTarget(editing.entry)}
                        />
                    )
                )}
            </Suspense>
        </div>
    );

    if (viewer?.kind === "photo") {
        const position = photos.findIndex((photo) => photo.path === viewer.path);
        return (
            <>
                <PhotoViewer entry={viewer} position={Math.max(0, position)} count={photos.length} onClose={() => setViewer(null)} onStep={stepPhoto} onTrash={() => setTrashTarget([viewer])} />
                {dialogs}
            </>
        );
    }

    if (viewer) {
        return (
            <>
                <MediaPage
                    entry={viewer}
                    tracks={tracks}
                    onSelect={(entry) => {
                        setSelected(entry.path);
                        setViewer(entry);
                    }}
                    onClose={() => setViewer(null)}
                    onTrash={() => setTrashTarget([viewer])}
                    onOpenWith={() => {
                        setOpenWithTarget(viewer);
                        setViewer(null);
                    }}
                />
                {dialogs}
            </>
        );
    }

    const toggleFavorite = (path: string) => update({ favorites: settings.favorites.includes(path) ? settings.favorites.filter((item) => item !== path) : [...settings.favorites, path] });
    const directoryActions = (path: string) => (
        <>
            <ContextMenuItem onClick={() => openTab(path)}>
                <IconPlus />
                Open in New Tab
            </ContextMenuItem>
            {path === TRASH ? (
                <ContextMenuItem variant="destructive" disabled={busy !== null} onClick={() => setEmptyTrashOpen(true)}>
                    <IconTrashX />
                    Empty Trash
                </ContextMenuItem>
            ) : (
                <>
                    <ContextMenuItem onClick={() => api.openTerminal(path).catch((error) => toast.error(errorMessage(error)))}>
                        <IconTerminal2 />
                        Open in Terminal
                    </ContextMenuItem>
                    <ContextMenuItem onClick={() => toggleFavorite(path)}>
                        <IconStar />
                        {settings.favorites.includes(path) ? "Remove from Favorites" : "Add to Favorites"}
                    </ContextMenuItem>
                </>
            )}
        </>
    );
    const itemMenu = (entry: Entry) => (
        <>
            {selectedEntry && (
                <>
                    {entry.directory && !inTrash && directoryActions(entry.path)}
                    <ContextMenuItem onClick={() => activate(entry)}>
                        {entry.directory ? <IconFolderOpen /> : entry.kind ? <IconEye /> : <IconExternalLink />}
                        Open
                    </ContextMenuItem>
                    <ContextMenuItem onClick={() => setOpenWithTarget(entry)}>
                        <IconAppWindow />
                        Open With…
                    </ContextMenuItem>
                    <ContextMenuItem onClick={() => setPropertiesTarget(entry)}>
                        <IconInfoCircle />
                        Properties
                    </ContextMenuItem>
                    <ContextMenuSeparator />
                </>
            )}
            {inTrash ? (
                <>
                    <ContextMenuItem disabled={busy !== null} onClick={() => restore(selectedEntries)}>
                        <IconRestore />
                        Restore
                    </ContextMenuItem>
                    <ContextMenuItem variant="destructive" disabled={busy !== null} onClick={() => setDeleteTarget(selectedEntries)}>
                        <IconTrashX />
                        Delete Permanently
                        <ContextMenuShortcut>Del</ContextMenuShortcut>
                    </ContextMenuItem>
                </>
            ) : (
                <>
                    <ContextMenuItem onClick={() => stage(true)}>
                        <IconScissors />
                        Cut
                        <ContextMenuShortcut>Ctrl+X</ContextMenuShortcut>
                    </ContextMenuItem>
                    <ContextMenuItem onClick={() => stage(false)}>
                        <IconCopy />
                        Copy
                        <ContextMenuShortcut>Ctrl+C</ContextMenuShortcut>
                    </ContextMenuItem>
                    <ContextMenuItem disabled={!selectedEntry} onClick={() => setNameRequest({ mode: "rename", entry })}>
                        <IconPencil />
                        Rename
                        <ContextMenuShortcut>F2</ContextMenuShortcut>
                    </ContextMenuItem>
                    <ContextMenuSeparator />
                    <ContextMenuItem variant="destructive" disabled={!canTrashSelection} onClick={() => setTrashTarget(selectedEntries)}>
                        <IconTrash />
                        Move to Trash
                        <ContextMenuShortcut>Del</ContextMenuShortcut>
                    </ContextMenuItem>
                    <ContextMenuItem variant="destructive" onClick={() => setDeleteTarget(selectedEntries)}>
                        <IconTrashX />
                        Delete Permanently
                        <ContextMenuShortcut>Shift+Del</ContextMenuShortcut>
                    </ContextMenuItem>
                </>
            )}
        </>
    );

    const folderMenu = (
        <>
            {directoryActions(current)}
            {!inTrash && (
                <>
                    <ContextMenuItem onClick={() => setNameRequest({ mode: "new" })}>
                        <IconFolderPlus />
                        New Directory
                        <ContextMenuShortcut>Ctrl+Shift+N</ContextMenuShortcut>
                    </ContextMenuItem>
                    <ContextMenuItem disabled={!clipboard || busy !== null} onClick={paste}>
                        <IconClipboard />
                        Paste
                        <ContextMenuShortcut>Ctrl+V</ContextMenuShortcut>
                    </ContextMenuItem>
                </>
            )}
            <ContextMenuSeparator />
            <ContextMenuCheckboxItem checked={settings.showHidden} onCheckedChange={toggleHidden}>
                Show Hidden Files
                <ContextMenuShortcut>Ctrl+H</ContextMenuShortcut>
            </ContextMenuCheckboxItem>
            <ContextMenuItem onClick={() => void reload()}>
                <IconRefresh />
                Reload Directory
                <ContextMenuShortcut>F5</ContextMenuShortcut>
            </ContextMenuItem>
        </>
    );

    const isGrid = settings.view === "grid";
    const visitFromSidebar = (path: string) => {
        if (editing || pdf) openTab(path);
        else void visit(path);
    };
    const sidebarDirectory = (key: string, path: string, label: string, icon: ReactNode) => (
        <ContextMenu key={key}>
            <ContextMenuTrigger
                render={
                    <Button
                        variant="ghost"
                        title={path}
                        data-drop-path={path}
                        onClick={() => visitFromSidebar(path)}
                        onAuxClick={(event) => {
                            if (event.button === 1) openTab(path);
                        }}
                        className={cn("justify-start gap-2.5 font-normal", current === path && "bg-muted font-medium", dropTarget === path && "ring-2 ring-brand")}
                    />
                }
            >
                {icon}
                <span className="truncate">{label}</span>
            </ContextMenuTrigger>
            <ContextMenuContent>{directoryActions(path)}</ContextMenuContent>
        </ContextMenu>
    );

    const sidebar = (
        <aside className="flex w-52 shrink-0 flex-col border-r bg-sidebar">
            <div data-tauri-drag-region className="flex h-12 shrink-0 items-center gap-2 px-4 font-heading font-semibold">
                <IconSnowflake className="pointer-events-none size-5 text-brand" />
                <span className="pointer-events-none">FrostNova</span>
            </div>
            <nav className="flex flex-1 flex-col gap-0.5 overflow-y-auto px-2 pb-2">
                <p className="px-2 pt-2 pb-1 text-xs font-medium text-muted-foreground">User Directories</p>
                {places.filter((place) => place.icon !== "root").map((place) => sidebarDirectory(place.icon, place.path, place.label, <PlaceIcon name={place.icon} />))}
                {settings.favorites.map((path) => sidebarDirectory(path, path, baseName(path), <IconStar />))}
                {sidebarDirectory("trash", TRASH, "Trash", <IconTrash />)}
                <StorageVolumes
                    root={sidebarDirectory("root", "/", "File System", <PlaceIcon name="root" />)}
                    onVisit={visitFromSidebar}
                    onUnmount={(path) => {
                        if (currentRef.current === path || currentRef.current.startsWith(`${path}/`)) {
                            void visit(places.find((place) => place.icon === "home")?.path ?? "/");
                        }
                    }}
                />
            </nav>
            <div className="p-2">
                <Button variant="ghost" className="w-full justify-start gap-2.5 font-normal" onClick={() => setSettingsOpen(true)}>
                    <IconSettings />
                    Settings
                </Button>
            </div>
        </aside>
    );

    const browser = (
        <>
            <header data-tauri-drag-region className="flex h-12 shrink-0 items-center gap-1 border-b px-2">
                <IconButton label="Back (Alt+Left)" disabled={history.position === 0} onClick={() => void step(-1)}>
                    <IconArrowLeft />
                </IconButton>
                <IconButton label="Forward (Alt+Right)" disabled={history.position >= history.items.length - 1} onClick={() => void step(1)}>
                    <IconArrowRight />
                </IconButton>
                <IconButton label="Parent directory (Alt+Up)" disabled={!listing?.parent} onClick={goParent}>
                    <IconArrowUp />
                </IconButton>
                <form
                    className="mx-1 min-w-0 flex-1"
                    onSubmit={(event) => {
                        event.preventDefault();
                        void openLocation();
                    }}
                >
                    <Input ref={locationRef} aria-label="Location" placeholder="Enter a directory path" spellCheck={false} value={location} onChange={(event) => setLocation(event.target.value)} className="font-mono text-xs" />
                </form>
                <IconButton
                    label="Filter this directory (Ctrl+F)"
                    pressed={filterOpen}
                    onClick={() => {
                        if (filterOpen) setFilter("");
                        setFilterOpen(!filterOpen);
                    }}
                >
                    <IconFilter />
                </IconButton>
                <ToggleGroup
                    size="sm"
                    value={[settings.view]}
                    onValueChange={(value) => {
                        const view = value[0] as "grid" | "list" | undefined;
                        if (view) update({ view });
                    }}
                >
                    <ToggleGroupItem value="grid" aria-label="Grid view">
                        <IconLayoutGrid />
                    </ToggleGroupItem>
                    <ToggleGroupItem value="list" aria-label="List view">
                        <IconList />
                    </ToggleGroupItem>
                </ToggleGroup>
                <DropdownMenu>
                    <DropdownMenuTrigger render={<Button variant="ghost" size="icon" aria-label="File actions" />}>
                        <IconDotsVertical />
                    </DropdownMenuTrigger>
                    <DropdownMenuContent align="end" className="w-60">
                        <DropdownMenuItem disabled={inTrash} onClick={() => setNameRequest({ mode: "new" })}>
                            <IconFolderPlus />
                            New Directory
                            <DropdownMenuShortcut>Ctrl+Shift+N</DropdownMenuShortcut>
                        </DropdownMenuItem>
                        <DropdownMenuSeparator />
                        <DropdownMenuItem disabled={!selectedEntries.length || inTrash} onClick={() => stage(false)}>
                            <IconCopy />
                            Copy
                            <DropdownMenuShortcut>Ctrl+C</DropdownMenuShortcut>
                        </DropdownMenuItem>
                        <DropdownMenuItem disabled={!selectedEntries.length || inTrash} onClick={() => stage(true)}>
                            <IconScissors />
                            Cut
                            <DropdownMenuShortcut>Ctrl+X</DropdownMenuShortcut>
                        </DropdownMenuItem>
                        <DropdownMenuItem disabled={!clipboard || busy !== null || inTrash} onClick={paste}>
                            <IconClipboard />
                            Paste
                            <DropdownMenuShortcut>Ctrl+V</DropdownMenuShortcut>
                        </DropdownMenuItem>
                        <DropdownMenuItem disabled={!selectedEntry || inTrash} onClick={() => selectedEntry && setNameRequest({ mode: "rename", entry: selectedEntry })}>
                            <IconPencil />
                            Rename Selected
                            <DropdownMenuShortcut>F2</DropdownMenuShortcut>
                        </DropdownMenuItem>
                        <DropdownMenuItem disabled={!selectedEntry} onClick={() => selectedEntry && setOpenWithTarget(selectedEntry)}>
                            <IconAppWindow />
                            Open Selected With…
                        </DropdownMenuItem>
                        <DropdownMenuItem disabled={!selectedEntry} onClick={() => selectedEntry && setPropertiesTarget(selectedEntry)}>
                            <IconInfoCircle />
                            Properties
                        </DropdownMenuItem>
                        <DropdownMenuItem variant="destructive" disabled={!canTrashSelection} onClick={() => setTrashTarget(selectedEntries)}>
                            <IconTrash />
                            Move Selected to Trash
                            <DropdownMenuShortcut>Del</DropdownMenuShortcut>
                        </DropdownMenuItem>
                        <DropdownMenuItem variant="destructive" disabled={!selectedEntries.length} onClick={() => setDeleteTarget(selectedEntries)}>
                            <IconTrashX />
                            Delete Selected Permanently
                            <DropdownMenuShortcut>Shift+Del</DropdownMenuShortcut>
                        </DropdownMenuItem>
                        <DropdownMenuSeparator />
                        <DropdownMenuCheckboxItem checked={settings.showHidden} onCheckedChange={toggleHidden}>
                            Show Hidden Files
                            <DropdownMenuShortcut>Ctrl+H</DropdownMenuShortcut>
                        </DropdownMenuCheckboxItem>
                        <DropdownMenuItem onClick={() => void reload()}>
                            <IconRefresh />
                            Reload Directory
                            <DropdownMenuShortcut>F5</DropdownMenuShortcut>
                        </DropdownMenuItem>
                        <DropdownMenuSeparator />
                        <DropdownMenuItem onClick={() => setSettingsOpen(true)}>
                            <IconSettings />
                            Settings
                            <DropdownMenuShortcut>Ctrl+,</DropdownMenuShortcut>
                        </DropdownMenuItem>
                    </DropdownMenuContent>
                </DropdownMenu>
            </header>

            {filterOpen && (
                <div className="flex shrink-0 items-center gap-1 border-b px-2 py-1.5">
                    <Input ref={filterRef} autoFocus aria-label="Filter" placeholder="Filter files by name" value={filter} onChange={(event) => setFilter(event.target.value)} className="h-7" />
                    <IconButton
                        label="Close filter"
                        onClick={() => {
                            setFilter("");
                            setFilterOpen(false);
                        }}
                    >
                        <IconX />
                    </IconButton>
                </div>
            )}

            <ContextMenu>
                <ContextMenuTrigger
                    className="min-h-0 flex-1"
                    onContextMenu={(event) => {
                        const element = (event.target as HTMLElement).closest<HTMLElement>("[data-entry-path]");
                        const entry = element ? (visible.find((entry) => entry.path === element.dataset.entryPath) ?? null) : null;
                        setMenuEntry(entry);
                        if (!entry || !selection.has(entry.path)) setSelected(entry?.path ?? null);
                    }}
                >
                    <ScrollArea
                        className={cn("h-full", dropTarget === current && "bg-brand/5 ring-2 ring-brand ring-inset")}
                        data-drop-path={current}
                        onPointerDown={(event) => {
                            const element = event.target as HTMLElement;
                            const viewport = element.closest<HTMLElement>('[data-slot="scroll-area-viewport"]');
                            if (!viewport || element.closest("[data-entry-path]") || event.button !== 0 || event.pointerType === "touch") return;
                            const base = event.ctrlKey || event.shiftKey ? selection : new Set<string>();
                            marquee.current = { x: event.clientX, y: event.clientY, base, toggle: event.ctrlKey, viewport, scrollTop: viewport.scrollTop };
                            if (!base.size) setSelected(null);
                            viewport.focus({ preventScroll: true });
                            event.currentTarget.setPointerCapture(event.pointerId);
                            event.preventDefault();
                        }}
                    >
                        {loadError ? (
                            <Empty className="h-full">
                                <EmptyHeader>
                                    <EmptyMedia variant="icon">
                                        <IconFolderX />
                                    </EmptyMedia>
                                    <EmptyTitle>This directory cannot be opened</EmptyTitle>
                                    <EmptyDescription>{loadError}</EmptyDescription>
                                </EmptyHeader>
                            </Empty>
                        ) : visible.length === 0 && listing ? (
                            <Empty className="h-full min-h-64">
                                <EmptyHeader>
                                    <EmptyMedia variant="icon">{filter ? <IconFilter /> : <IconFolderOpen />}</EmptyMedia>
                                    <EmptyTitle>{filter ? "No matching items" : inTrash ? "The Trash is empty" : "This directory is empty"}</EmptyTitle>
                                    <EmptyDescription>{filter ? `Nothing here matches “${filter}”.` : inTrash ? "Items you move to the Trash appear here." : "Drop files here to copy them into this directory."}</EmptyDescription>
                                </EmptyHeader>
                            </Empty>
                        ) : (
                            <div ref={itemsRef} className={cn("p-2", isGrid ? "grid grid-cols-[repeat(auto-fill,minmax(6.5rem,1fr))] gap-1" : "flex flex-col")}>
                                {!isGrid && (
                                    <div className="grid grid-cols-[minmax(0,1fr)_6rem_10rem] gap-3 px-2 pb-1 text-xs text-muted-foreground">
                                        <span>Name</span>
                                        <span className="text-right">Size</span>
                                        <span>{inTrash ? "Date Deleted" : groups ? "Date Added" : "Modified"}</span>
                                    </div>
                                )}
                                {visible.map((entry, index) => {
                                    const isSelected = selection.has(entry.path);
                                    const isTarget = entry.directory && dropTarget === entry.path;
                                    const isCut = clipboard?.cut && clipboard.paths.includes(entry.path);
                                    const heading = groups?.get(index);
                                    const date = groups ? entry.added : entry.modified;
                                    return (
                                        <Fragment key={entry.path}>
                                            {heading && <h2 className="col-span-full border-b px-2 pt-3 pb-1.5 text-xs font-semibold text-muted-foreground">{heading}</h2>}
                                            <div
                                                data-index={index}
                                                data-entry-path={entry.path}
                                                data-drop-path={entry.directory ? entry.path : undefined}
                                                title={entry.original ? `${entry.name}\nOriginal location: ${entry.original}` : entry.name}
                                                draggable={!busy && !inTrash}
                                                onDragStart={(event) => startDrag(event, entry)}
                                                onDragEnd={cancelDrag}
                                                onClick={(event) => selectItem(entry.path, event.ctrlKey, event.shiftKey)}
                                                onAuxClick={(event) => {
                                                    if (entry.directory && event.button === 1) openTab(entry.path);
                                                }}
                                                onDoubleClick={() => activate(entry)}
                                                className={cn(
                                                    "rounded-lg transition-colors select-none hover:bg-muted/70",
                                                    isGrid ? "flex flex-col items-center gap-1.5 px-1.5 pt-2.5 pb-2 text-center" : "grid grid-cols-[minmax(0,1fr)_6rem_10rem] items-center gap-3 px-2 py-1.5",
                                                    isSelected && "bg-brand/15 ring-1 ring-brand/40 hover:bg-brand/20",
                                                    isTarget && "bg-brand/20 ring-2 ring-brand",
                                                    isCut && "opacity-50",
                                                )}
                                            >
                                                {isGrid ? (
                                                    <>
                                                        <FileIcon entry={entry} className="size-12" />
                                                        <span className="line-clamp-2 w-full text-xs break-all">{entry.name}</span>
                                                    </>
                                                ) : (
                                                    <>
                                                        <span className="flex min-w-0 items-center gap-2.5">
                                                            <FileIcon entry={entry} className="size-5" />
                                                            <span className="truncate">{entry.name}</span>
                                                        </span>
                                                        <span className="text-right text-xs text-muted-foreground tabular-nums">{entry.directory ? "—" : formatSize(entry.size)}</span>
                                                        <span className="truncate text-xs text-muted-foreground tabular-nums">{date === null ? "—" : new Date(date).toLocaleString()}</span>
                                                    </>
                                                )}
                                            </div>
                                        </Fragment>
                                    );
                                })}
                            </div>
                        )}
                    </ScrollArea>
                </ContextMenuTrigger>
                <ContextMenuContent className="w-64">{menuEntry ? itemMenu(menuEntry) : folderMenu}</ContextMenuContent>
            </ContextMenu>
        </>
    );

    const disk = listing?.disk;
    const diskStatus = disk ? `${formatSize(disk.used)} / ${formatSize(disk.total)} (${(100 * (disk.used / disk.total)).toFixed(1)}%)` : "Unavailable";
    const speed = progress && operationSpeed(progress);
    const status = progress && operationStatus(progress);

    return (
        <div
            className="flex h-full"
            onDragEnter={(event) => {
                if (dragged.current.length) event.preventDefault();
            }}
            onDragOver={(event) => {
                if (!dragged.current.length) return;
                event.preventDefault();
                copyDrop.current = event.ctrlKey;
                event.dataTransfer.dropEffect = event.ctrlKey ? "copy" : "move";
            }}
        >
            {sidebar}
            <main className="flex min-w-0 flex-1 flex-col bg-background">
                {tabBar}
                {documentView || browser}
                <footer className="flex h-8 shrink-0 items-center gap-2 border-t px-3 text-xs text-muted-foreground">
                    {busy && (
                        <>
                            <IconLoader2 className="size-3.5 shrink-0 animate-spin" />
                            <span className="shrink-0">{busy}</span>
                            {progress && (
                                <>
                                    <Progress aria-label={busy} value={operationPercent(progress)} className="w-32 min-w-8" />
                                    {speed && (
                                        <span className="shrink-0 whitespace-nowrap tabular-nums" title="Average operation speed">
                                            {speed}
                                        </span>
                                    )}
                                    <span className="min-w-0 truncate tabular-nums" title={status ?? undefined}>
                                        {status}
                                    </span>
                                    {progress.current && <span className="min-w-0 truncate">{progress.current}</span>}
                                </>
                            )}
                            <Separator orientation="vertical" className="h-3" />
                        </>
                    )}
                    {!documentView && !(busy && progress) && (
                        <>
                            <span className="truncate">{notice ?? (listing ? `${filter ? `${visible.length} of ` : ""}${entries.length} items${listing.skipped > 0 ? ` · ${listing.skipped} with unsupported names not shown` : ""}` : "")}</span>
                            {selectedEntries.length > 1 && <span className="shrink-0">{selectedEntries.length} selected</span>}
                            {selectedEntry && !selectedEntry.directory && (
                                <span className="truncate tabular-nums">
                                    {selectedEntry.name} · {formatSize(selectedEntry.size)}
                                </span>
                            )}
                        </>
                    )}
                    <span className={cn("ml-auto whitespace-nowrap tabular-nums", busy && progress ? "min-w-0 truncate" : "shrink-0")} title={`Disk space: ${diskStatus}`}>
                        Disk: {diskStatus}
                    </span>
                </footer>
            </main>
            {rectangle && <div className="pointer-events-none fixed z-40 border border-brand bg-brand/15" style={{ left: rectangle.x, top: rectangle.y, width: rectangle.width, height: rectangle.height }} />}
            {dialogs}
        </div>
    );
}
