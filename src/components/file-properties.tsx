import { useEffect, useState } from "react";

import { IconCopy } from "@tabler/icons-react";
import { toast } from "sonner";

import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Separator } from "@/components/ui/separator";
import { api, type Checksums, type Entry, errorMessage, type FileProperties, formatSize } from "@/lib/api";

function duration(seconds: number) {
    const total = Math.floor(seconds);
    const minutes = Math.floor(total / 60);
    return `${Math.floor(minutes / 60)}:${String(minutes % 60).padStart(2, "0")}:${String(total % 60).padStart(2, "0")}`;
}

function Property({ label, value }: { label: string; value: string }) {
    return (
        <div className="grid grid-cols-[6.5rem_minmax(0,1fr)] gap-2">
            <dt className="text-muted-foreground">{label}</dt>
            <dd className="break-words">{value}</dd>
        </div>
    );
}

function FileChecksums({ path }: { path: string }) {
    const [hashes, setHashes] = useState<Checksums | null>(null);
    const [error, setError] = useState<string | null>(null);
    useEffect(() => {
        let active = true;
        // Don't start an extra disk read when React immediately remounts this effect.
        queueMicrotask(() => {
            if (!active) return;
            api.fileChecksums(path)
                .then((result) => {
                    if (active) setHashes(result);
                })
                .catch((error) => {
                    if (active) setError(errorMessage(error));
                });
        });
        return () => {
            active = false;
        };
    }, [path]);

    return (
        <section aria-labelledby="checksums-heading" className="grid gap-2">
            <h3 id="checksums-heading" className="text-sm font-medium">
                Checksums
            </h3>
            {error ? (
                <p role="alert" className="text-sm text-muted-foreground">
                    {error}
                </p>
            ) : hashes ? (
                <div className="grid gap-2">
                    {(["md5", "sha256", "sha512"] as const).map((algorithm) => (
                        <div key={algorithm} className="min-w-0 rounded-md border bg-muted/40 px-3 pb-2">
                            <div className="flex items-center justify-between">
                                <span className="text-xs font-medium uppercase">{algorithm}</span>
                                <Button
                                    type="button"
                                    variant="ghost"
                                    size="icon-sm"
                                    aria-label={`Copy ${algorithm.toUpperCase()}`}
                                    title={`Copy ${algorithm.toUpperCase()}`}
                                    onClick={async () => {
                                        try {
                                            await navigator.clipboard.writeText(hashes[algorithm]);
                                            toast.success(`${algorithm.toUpperCase()} copied`);
                                        } catch (error) {
                                            toast.error("Could not copy the checksum", { description: errorMessage(error) });
                                        }
                                    }}
                                >
                                    <IconCopy />
                                </Button>
                            </div>
                            <pre className="select-all whitespace-pre-wrap break-all text-xs">
                                <code>{hashes[algorithm]}</code>
                            </pre>
                        </div>
                    ))}
                </div>
            ) : (
                <p role="status" className="text-sm text-muted-foreground">
                    Calculating checksums…
                </p>
            )}
        </section>
    );
}

export function FilePropertiesDialog({ entry, onClose }: { entry: Entry; onClose: () => void }) {
    const [properties, setProperties] = useState<FileProperties | null>(null);
    const [error, setError] = useState<string | null>(null);
    const image = (properties?.mime ?? entry.mime).startsWith("image/") || entry.kind === "photo";

    useEffect(() => {
        let active = true;
        api.fileProperties(entry.path)
            .then((result) => {
                if (active) setProperties(result);
            })
            .catch((error) => {
                if (active) setError(errorMessage(error));
            });
        return () => {
            active = false;
        };
    }, [entry.path]);

    return (
        <Dialog
            open
            onOpenChange={(open) => {
                if (!open) onClose();
            }}
        >
            <DialogContent className="max-h-[85vh] overflow-y-auto sm:max-w-lg">
                <DialogHeader>
                    <DialogTitle>Properties</DialogTitle>
                    <DialogDescription className="break-all">{entry.name}</DialogDescription>
                </DialogHeader>
                <dl className="grid gap-2">
                    <Property label="Path" value={entry.path} />
                    <Property label="MIME type" value={properties?.mime ?? entry.mime} />
                    {!entry.directory && <Property label="Size" value={formatSize(properties?.size ?? entry.size)} />}
                    {(properties?.modified ?? entry.modified) !== null && <Property label="Modified" value={new Date(properties?.modified ?? entry.modified ?? 0).toLocaleString()} />}
                    {properties && (
                        <>
                            <Property label="Permissions" value={properties.permissions} />
                            <Property label="Owner / group" value={`${properties.uid} / ${properties.gid}`} />
                            {properties.link && <Property label="Link target" value={properties.link} />}
                        </>
                    )}
                </dl>
                {error && (
                    <p role="alert" className="text-destructive">
                        {error}
                    </p>
                )}
                {!error && !properties && (
                    <p role="status" className="text-muted-foreground">
                        Loading details…
                    </p>
                )}
                {properties?.mediaError && <p className="text-muted-foreground">{properties.mediaError}</p>}
                {properties?.media && (
                    <>
                        <Separator />
                        <dl className="grid gap-2">
                            {properties.media.format && !image && <Property label="Container" value={properties.media.format} />}
                            {properties.media.duration !== null && <Property label="Duration" value={duration(properties.media.duration)} />}
                            {properties.media.streams.map((stream, index) => {
                                const resolution = stream.width && stream.height ? `${stream.width} × ${stream.height} px` : null;
                                const bitrate = Number(stream.bit_rate);
                                const details = [
                                    stream.codec_long_name ?? stream.codec_name ?? "Unknown codec",
                                    stream.profile !== "unknown" ? stream.profile : null,
                                    image ? null : resolution,
                                    stream.pix_fmt,
                                    stream.sample_rate ? `${stream.sample_rate} Hz` : null,
                                    stream.channel_layout ?? (stream.channels ? `${stream.channels} ch` : null),
                                    Number.isFinite(bitrate) && bitrate > 0 ? `${(bitrate / 1000).toLocaleString()} kb/s` : null,
                                ];
                                return (
                                    <div key={stream.index} className="grid gap-2">
                                        <Property label={image ? (properties.media?.streams.length === 1 ? "Image codec" : `Image ${index + 1}`) : `${stream.codec_type ?? "Stream"} ${index + 1}`} value={details.filter(Boolean).join(" · ")} />
                                        {image && resolution && <Property label="Resolution" value={resolution} />}
                                    </div>
                                );
                            })}
                        </dl>
                    </>
                )}
                {!entry.directory && (
                    <>
                        <Separator />
                        <FileChecksums key={entry.path} path={entry.path} />
                    </>
                )}
            </DialogContent>
        </Dialog>
    );
}
