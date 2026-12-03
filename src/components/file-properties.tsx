import { useEffect, useState } from "react";

import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Separator } from "@/components/ui/separator";
import { api, type Entry, errorMessage, type FileProperties, formatSize } from "@/lib/api";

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

export function FilePropertiesDialog({ entry, onClose }: { entry: Entry; onClose: () => void }) {
    const [properties, setProperties] = useState<FileProperties | null>(null);
    const [error, setError] = useState<string | null>(null);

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
                            {properties.media.format && <Property label="Container" value={properties.media.format} />}
                            <Property label="Duration" value={properties.media.duration === null ? "Unknown" : duration(properties.media.duration)} />
                            {properties.media.streams.map((stream, index) => (
                                <Property
                                    key={stream.index}
                                    label={`${stream.codec_type ?? "Stream"} ${index + 1}`}
                                    value={[stream.codec_long_name ?? stream.codec_name ?? "Unknown codec", stream.width && stream.height ? `${stream.width} × ${stream.height}` : null, stream.sample_rate ? `${stream.sample_rate} Hz` : null, stream.channels ? `${stream.channels} ch` : null].filter(Boolean).join(" · ")}
                                />
                            ))}
                        </dl>
                    </>
                )}
            </DialogContent>
        </Dialog>
    );
}
