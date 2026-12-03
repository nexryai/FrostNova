import { useEffect, useRef, useState } from "react";

import { HighlightStyle, LanguageDescription, syntaxHighlighting } from "@codemirror/language";
import { languages } from "@codemirror/language-data";
import { Compartment, EditorState, type Text } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { tags as t } from "@lezer/highlight";
import { IconAppWindow, IconArrowLeft, IconDeviceFloppy, IconLoader2, IconLock } from "@tabler/icons-react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { basicSetup } from "codemirror";
import { toast } from "sonner";

import { useSettings } from "@/components/settings-provider";
import { AlertDialog, AlertDialogCancel, AlertDialogContent, AlertDialogDescription, AlertDialogFooter, AlertDialogHeader, AlertDialogTitle } from "@/components/ui/alert-dialog";
import { Button } from "@/components/ui/button";
import { Kbd } from "@/components/ui/kbd";
import { Separator } from "@/components/ui/separator";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { api, type Entry, errorMessage, type TextFile } from "@/lib/api";

const MONOSPACE = 'ui-monospace, "JetBrains Mono", "Cascadia Code", "Fira Code", "DejaVu Sans Mono", Menlo, monospace';

const tint = (color: string, amount: number) => `color-mix(in oklab, ${color} ${amount}%, transparent)`;

const editorTheme = EditorView.theme({
    "&": {
        height: "100%",
        fontSize: "13px",
        color: "var(--foreground)",
        backgroundColor: "transparent",
    },
    "&.cm-focused": { outline: "none" },
    ".cm-scroller": { fontFamily: MONOSPACE, lineHeight: "1.6" },
    ".cm-content": { caretColor: "var(--brand)", padding: "8px 0" },
    ".cm-cursor, .cm-dropCursor": {
        borderLeftColor: "var(--brand)",
        borderLeftWidth: "2px",
    },
    "&.cm-focused > .cm-scroller > .cm-selectionLayer .cm-selectionBackground, .cm-selectionBackground, .cm-content ::selection": { backgroundColor: `${tint("var(--brand)", 28)} !important` },
    ".cm-activeLine": { backgroundColor: tint("var(--foreground)", 4) },
    ".cm-gutters": {
        backgroundColor: "transparent",
        color: "var(--muted-foreground)",
        border: "none",
        borderRight: "1px solid var(--border)",
    },
    ".cm-activeLineGutter": {
        backgroundColor: "transparent",
        color: "var(--foreground)",
    },
    ".cm-lineNumbers .cm-gutterElement": { padding: "0 12px 0 16px" },
    ".cm-foldGutter .cm-gutterElement": { padding: "0 4px" },
    ".cm-matchingBracket, .cm-focused .cm-matchingBracket": {
        backgroundColor: tint("var(--brand)", 20),
        outline: `1px solid ${tint("var(--brand)", 50)}`,
    },
    ".cm-selectionMatch": { backgroundColor: tint("var(--brand)", 14) },
    ".cm-searchMatch": {
        backgroundColor: tint("oklch(0.83 0.17 85)", 35),
        borderRadius: "2px",
    },
    ".cm-searchMatch.cm-searchMatch-selected": {
        backgroundColor: tint("var(--brand)", 45),
    },
    ".cm-foldPlaceholder": {
        backgroundColor: "var(--muted)",
        color: "var(--muted-foreground)",
        border: "none",
        borderRadius: "4px",
        padding: "0 6px",
    },
    ".cm-panels": {
        backgroundColor: "var(--popover)",
        color: "var(--popover-foreground)",
    },
    ".cm-panels.cm-panels-top": { borderBottom: "1px solid var(--border)" },
    ".cm-panels.cm-panels-bottom": { borderTop: "1px solid var(--border)" },
    ".cm-panel.cm-search": {
        padding: "8px 36px 8px 12px",
        fontFamily: "var(--font-sans)",
        fontSize: "12px",
    },
    ".cm-panel.cm-search label": { marginRight: "8px" },
    ".cm-panel.cm-search [name=close]": {
        top: "8px",
        right: "10px",
        fontSize: "16px",
        color: "var(--muted-foreground)",
    },
    ".cm-textfield": {
        height: "28px",
        padding: "0 8px",
        margin: "0 6px 0 0",
        border: "1px solid var(--input)",
        borderRadius: "calc(var(--radius) * 0.8)",
        backgroundColor: "transparent",
        color: "inherit",
        fontSize: "12px",
        outline: "none",
    },
    ".cm-textfield:focus": {
        borderColor: "var(--ring)",
        boxShadow: `0 0 0 3px ${tint("var(--ring)", 50)}`,
    },
    ".cm-button": {
        height: "28px",
        padding: "0 10px",
        margin: "0 6px 0 0",
        border: "none",
        borderRadius: "calc(var(--radius) * 0.8)",
        backgroundImage: "none",
        backgroundColor: "var(--secondary)",
        color: "var(--secondary-foreground)",
        fontSize: "12px",
    },
    ".cm-button:active": { backgroundImage: "none" },
    ".cm-tooltip": {
        backgroundColor: "var(--popover)",
        color: "var(--popover-foreground)",
        border: "1px solid var(--border)",
        borderRadius: "var(--radius)",
        overflow: "hidden",
    },
    ".cm-tooltip-autocomplete > ul > li": { padding: "2px 8px" },
    ".cm-tooltip-autocomplete > ul > li[aria-selected]": {
        backgroundColor: "var(--accent)",
        color: "var(--accent-foreground)",
    },
});

const highlightStyle = HighlightStyle.define([
    {
        tag: [t.keyword, t.operatorKeyword, t.modifier, t.controlKeyword, t.definitionKeyword, t.moduleKeyword, t.self],
        color: "var(--syntax-keyword)",
    },
    {
        tag: [t.string, t.special(t.string), t.regexp, t.character, t.escape],
        color: "var(--syntax-string)",
    },
    {
        tag: [t.number, t.bool, t.null, t.atom, t.unit],
        color: "var(--syntax-number)",
    },
    {
        tag: [t.comment, t.lineComment, t.blockComment, t.docComment],
        color: "var(--syntax-comment)",
        fontStyle: "italic",
    },
    {
        tag: [t.function(t.variableName), t.function(t.propertyName), t.function(t.definition(t.variableName)), t.macroName],
        color: "var(--syntax-function)",
    },
    {
        tag: [t.typeName, t.className, t.namespace, t.tagName, t.labelName],
        color: "var(--syntax-type)",
    },
    {
        tag: [t.propertyName, t.attributeName, t.definition(t.propertyName)],
        color: "var(--syntax-property)",
    },
    {
        tag: [t.operator, t.punctuation, t.bracket, t.separator],
        color: "var(--syntax-punctuation)",
    },
    { tag: [t.meta, t.processingInstruction], color: "var(--syntax-comment)" },
    { tag: t.heading, fontWeight: "bold", color: "var(--syntax-keyword)" },
    { tag: t.emphasis, fontStyle: "italic" },
    { tag: t.strong, fontWeight: "bold" },
    { tag: [t.link, t.url], textDecoration: "underline" },
    { tag: t.strikethrough, textDecoration: "line-through" },
    { tag: t.invalid, color: "var(--destructive)" },
]);

type Confirm = "close" | "overwrite";

interface TextEditorProps {
    entry: Entry;
    file: TextFile;
    onClose: () => void;
    onOpenWith: () => void;
    onNewTab: () => void;
    onCloseTab: () => void;
    onDirtyChange: (dirty: boolean) => void;
    closeRequest: { target: "tab" | "window" } | null;
    onCancelClose: () => void;
    onConfirmClose: (target: "tab" | "window") => void;
}

export default function TextEditor({ entry, file, onClose, onOpenWith, onNewTab, onCloseTab, onDirtyChange, closeRequest, onCancelClose, onConfirmClose }: TextEditorProps) {
    const { resolvedTheme } = useSettings();
    const hostRef = useRef<HTMLDivElement>(null);
    const viewRef = useRef<EditorView | null>(null);
    const snapshot = useRef<{ state: EditorState; scroll: ReturnType<EditorView["scrollSnapshot"]> } | null>(null);
    const savedRef = useRef<Text | null>(null);
    const modifiedRef = useRef(file.modified);
    const dirtyRef = useRef(false);
    const saveRef = useRef<(force?: boolean) => Promise<boolean>>(async () => false);
    const requestCloseRef = useRef(() => {});
    const themeCompartment = useRef(new Compartment());
    const languageCompartment = useRef(new Compartment());
    const [dirty, setDirty] = useState(false);
    const [saving, setSaving] = useState(false);
    const [language, setLanguage] = useState("Plain Text");
    const [cursor, setCursor] = useState({ line: 1, column: 1, selected: 0 });
    const [localConfirm, setConfirm] = useState<Confirm | null>(null);
    const confirm = localConfirm ?? closeRequest?.target ?? null;
    const crlf = file.content.includes("\r\n");

    const markDirty = (value: boolean) => {
        dirtyRef.current = value;
        setDirty(value);
        onDirtyChange(value);
    };

    const save = async (force = false) => {
        const view = viewRef.current;
        if (!view || file.readOnly) return false;
        const doc = view.state.doc;
        setSaving(true);
        try {
            modifiedRef.current = await api.writeText(entry.path, view.state.sliceDoc(), force ? null : modifiedRef.current);
            savedRef.current = doc;
            const current = viewRef.current?.state ?? snapshot.current?.state ?? view.state;
            const stillDirty = !current.doc.eq(doc);
            markDirty(stillDirty);
            return !stillDirty;
        } catch (error) {
            if (error === "changed") setConfirm("overwrite");
            else
                toast.error("The file was not saved", {
                    description: errorMessage(error),
                });
            return false;
        } finally {
            setSaving(false);
        }
    };
    const requestClose = () => {
        if (dirtyRef.current) setConfirm("close");
        else onClose();
    };

    useEffect(() => {
        saveRef.current = save;
        requestCloseRef.current = requestClose;
    });

    // Editor shortcuts work wherever the focus is, and take precedence over
    // CodeMirror's own bindings for the same keys.
    const confirmOpen = confirm !== null;
    useEffect(() => {
        if (confirmOpen) return;
        const handleKey = (event: KeyboardEvent) => {
            if (document.querySelector('[role="dialog"][data-open], [role="alertdialog"][data-open]')) return;
            const key = event.key.length === 1 ? event.key.toLowerCase() : event.key;
            const ctrl = event.ctrlKey && !event.altKey && !event.metaKey;
            let action: (() => void) | null = null;
            if (ctrl && key === "s") action = () => void saveRef.current();
            else if (ctrl && key === "w") action = onCloseTab;
            else if (ctrl && key === "t") action = onNewTab;
            else if (ctrl && key === "q") action = () => void getCurrentWindow().close();
            else if (event.altKey && !event.ctrlKey && key === "ArrowLeft") action = () => requestCloseRef.current();
            if (!action) return;
            event.preventDefault();
            event.stopPropagation();
            action();
        };
        window.addEventListener("keydown", handleKey, true);
        return () => window.removeEventListener("keydown", handleKey, true);
    }, [confirmOpen, onCloseTab, onNewTab]);

    // biome-ignore lint/correctness/useExhaustiveDependencies: The editor is initialized once per file; FileBrowser remounts it when the path changes.
    useEffect(() => {
        const host = hostRef.current;
        if (!host) return;
        const updateCursor = (state: EditorState) => {
            const range = state.selection.main;
            const line = state.doc.lineAt(range.head);
            setCursor({
                line: line.number,
                column: range.head - line.from + 1,
                selected: Math.abs(range.to - range.from),
            });
        };
        const view = new EditorView({
            parent: host,
            state:
                snapshot.current?.state ??
                EditorState.create({
                    doc: file.content,
                    extensions: [
                        basicSetup,
                        editorTheme,
                        syntaxHighlighting(highlightStyle),
                        themeCompartment.current.of(EditorView.darkTheme.of(false)),
                        languageCompartment.current.of([]),
                        EditorState.readOnly.of(file.readOnly),
                        EditorState.lineSeparator.of(crlf ? "\r\n" : "\n"),
                        EditorView.updateListener.of((update) => {
                            if (update.docChanged && savedRef.current) {
                                markDirty(!update.state.doc.eq(savedRef.current));
                            }
                            if (update.docChanged || update.selectionSet) {
                                updateCursor(update.state);
                            }
                        }),
                    ],
                }),
        });
        savedRef.current ??= view.state.doc;
        viewRef.current = view;
        if (snapshot.current) {
            view.dispatch({ effects: snapshot.current.scroll });
        }
        view.focus();

        let cancelled = false;
        const description = LanguageDescription.matchFilename(languages, entry.name);
        if (description) {
            description
                .load()
                .then((support) => {
                    if (cancelled) return;
                    view.dispatch({
                        effects: languageCompartment.current.reconfigure(support),
                    });
                    setLanguage(description.name);
                })
                .catch((error) => console.warn("Syntax highlighting failed:", error));
        }
        return () => {
            cancelled = true;
            // Activity disconnects the view while another tab is visible.
            snapshot.current = { state: view.state, scroll: view.scrollSnapshot() };
            view.destroy();
            viewRef.current = null;
        };
    }, []);

    useEffect(() => {
        viewRef.current?.dispatch({
            effects: themeCompartment.current.reconfigure(EditorView.darkTheme.of(resolvedTheme === "dark")),
        });
    }, [resolvedTheme]);

    const leave = (target: "tab" | "window" | "close") => {
        setConfirm(null);
        markDirty(false);
        if (target === "close") onClose();
        else onConfirmClose(target);
    };

    return (
        <div className="flex h-full flex-col bg-background">
            <header data-tauri-drag-region className="flex h-12 shrink-0 items-center gap-1 border-b px-2">
                <Tooltip>
                    <TooltipTrigger render={<Button variant="ghost" size="icon" aria-label="Back to files" onClick={requestClose} />}>
                        <IconArrowLeft />
                    </TooltipTrigger>
                    <TooltipContent>Back to files (Alt+Left)</TooltipContent>
                </Tooltip>
                <div data-tauri-drag-region className="flex min-w-0 flex-1 items-center gap-2 px-2">
                    <span className="pointer-events-none truncate font-medium">{entry.name}</span>
                    {dirty && <span className="pointer-events-none size-2 shrink-0 rounded-full bg-brand" aria-label="Unsaved changes" />}
                    {file.readOnly && (
                        <span className="pointer-events-none flex shrink-0 items-center gap-1 rounded-md bg-muted px-1.5 py-0.5 text-xs text-muted-foreground">
                            <IconLock className="size-3" />
                            Read-only
                        </span>
                    )}
                </div>
                <Tooltip>
                    <TooltipTrigger render={<Button variant="ghost" size="icon" aria-label="Open With" onClick={onOpenWith} />}>
                        <IconAppWindow />
                    </TooltipTrigger>
                    <TooltipContent>Open With…</TooltipContent>
                </Tooltip>
                <Button size="sm" className="ml-1" disabled={!dirty || file.readOnly || saving} onClick={() => void save()}>
                    {saving ? <IconLoader2 className="animate-spin" /> : <IconDeviceFloppy />}
                    Save
                    <Kbd className="ml-1 bg-primary-foreground/15 text-primary-foreground">Ctrl+S</Kbd>
                </Button>
            </header>
            <div ref={hostRef} className="min-h-0 flex-1" />
            <footer className="flex h-8 shrink-0 items-center gap-3 border-t px-3 text-xs text-muted-foreground tabular-nums">
                <span>
                    Ln {cursor.line}, Col {cursor.column}
                    {cursor.selected > 0 && ` (${cursor.selected} selected)`}
                </span>
                <span className="ml-auto">{language}</span>
                <Separator orientation="vertical" className="h-3" />
                <span>UTF-8</span>
                <Separator orientation="vertical" className="h-3" />
                <span>{crlf ? "CRLF" : "LF"}</span>
            </footer>

            <AlertDialog
                open={confirm !== null}
                onOpenChange={(open) => {
                    if (open) return;
                    setConfirm(null);
                    onCancelClose();
                }}
            >
                <AlertDialogContent>
                    {confirm === "overwrite" ? (
                        <>
                            <AlertDialogHeader>
                                <AlertDialogTitle>“{entry.name}” changed on disk</AlertDialogTitle>
                                <AlertDialogDescription>Another program modified the file after it was opened. Saving replaces those changes with yours.</AlertDialogDescription>
                            </AlertDialogHeader>
                            <AlertDialogFooter>
                                <AlertDialogCancel>Cancel</AlertDialogCancel>
                                <Button
                                    variant="destructive"
                                    disabled={saving}
                                    onClick={async () => {
                                        if (!(await save(true))) return;
                                        setConfirm(null);
                                        if (closeRequest) leave(closeRequest.target);
                                    }}
                                >
                                    Overwrite
                                </Button>
                            </AlertDialogFooter>
                        </>
                    ) : (
                        <>
                            <AlertDialogHeader>
                                <AlertDialogTitle>Save changes to “{entry.name}”?</AlertDialogTitle>
                                <AlertDialogDescription>Your changes will be lost if you don’t save them.</AlertDialogDescription>
                            </AlertDialogHeader>
                            <AlertDialogFooter>
                                <AlertDialogCancel>Cancel</AlertDialogCancel>
                                <Button variant="destructive" onClick={() => confirm && leave(confirm)}>
                                    Don’t Save
                                </Button>
                                <Button
                                    disabled={file.readOnly || saving}
                                    onClick={async () => {
                                        const target = confirm;
                                        if (target && (await save())) leave(target);
                                    }}
                                >
                                    Save
                                </Button>
                            </AlertDialogFooter>
                        </>
                    )}
                </AlertDialogContent>
            </AlertDialog>
        </div>
    );
}
