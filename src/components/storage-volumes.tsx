import { useEffect, useState } from "react";

import { IconDeviceSdCard, IconPlayerEject, IconRefresh } from "@tabler/icons-react";
import { toast } from "sonner";

import { AlertDialog, AlertDialogAction, AlertDialogCancel, AlertDialogContent, AlertDialogDescription, AlertDialogFooter, AlertDialogHeader, AlertDialogTitle } from "@/components/ui/alert-dialog";
import { Button } from "@/components/ui/button";
import { api, errorMessage, type StorageVolume } from "@/lib/api";

export function StorageVolumes({ onVisit, onUnmount }: { onVisit: (path: string) => void; onUnmount: (path: string) => void }) {
    const [volumes, setVolumes] = useState<StorageVolume[]>([]);
    const [error, setError] = useState<string | null>(null);
    const [target, setTarget] = useState<StorageVolume | null>(null);
    const [busy, setBusy] = useState(false);
    const [refresh, setRefresh] = useState(0);

    // biome-ignore lint/correctness/useExhaustiveDependencies: Refresh restarts discovery after a mount operation or a manual refresh.
    useEffect(() => {
        let active = true;
        const load = async () => {
            try {
                const result = await api.storageVolumes();
                if (active) {
                    setVolumes(result);
                    setError(null);
                }
            } catch (error) {
                if (active) setError(errorMessage(error));
            }
        };
        void load();
        const interval = window.setInterval(() => void load(), 4000);
        return () => {
            active = false;
            window.clearInterval(interval);
        };
    }, [refresh]);

    const apply = async (volume: StorageVolume) => {
        setBusy(true);
        try {
            await api.storageMount(volume.uuid, volume.managed);
            if (volume.managed && volume.mountpoint) onUnmount(volume.mountpoint);
            else onVisit(`/var/frostnova/mnt/${volume.uuid}`);
        } catch (error) {
            toast.error(errorMessage(error));
        } finally {
            setBusy(false);
            setTarget(null);
            setRefresh((value) => value + 1);
        }
    };

    return (
        <section className="mt-2 border-t pt-2" aria-label="External storage">
            <div className="flex items-center justify-between px-2">
                <span className="text-xs font-medium text-muted-foreground">External Storage</span>
                <Button variant="ghost" size="icon-xs" title="Refresh storage" aria-label="Refresh storage" onClick={() => setRefresh((value) => value + 1)}>
                    <IconRefresh />
                </Button>
            </div>
            {error && <p className="px-2 py-1 text-xs text-muted-foreground">{error}</p>}
            {!error && volumes.length === 0 && <p className="px-2 py-1 text-xs text-muted-foreground">No supported volumes</p>}
            {volumes.map((volume) => (
                <div key={volume.uuid} className="flex items-center">
                    <Button variant="ghost" className="min-w-0 flex-1 justify-start font-normal" title={`${volume.label} · ${volume.filesystem} · ${volume.mountpoint ?? volume.path}`} disabled={busy} onClick={() => (volume.mountpoint ? onVisit(volume.mountpoint) : setTarget(volume))}>
                        <IconDeviceSdCard className="text-brand" />
                        <span className="truncate">{volume.label}</span>
                    </Button>
                    {volume.managed && (
                        <Button variant="ghost" size="icon-sm" title={`Unmount ${volume.label}`} aria-label={`Unmount ${volume.label}`} disabled={busy} onClick={() => setTarget(volume)}>
                            <IconPlayerEject />
                        </Button>
                    )}
                </div>
            ))}
            <AlertDialog
                open={target !== null}
                onOpenChange={(open) => {
                    if (!open && !busy) setTarget(null);
                }}
            >
                <AlertDialogContent>
                    <AlertDialogHeader>
                        <AlertDialogTitle>
                            {target?.managed ? "Unmount" : "Mount"} {target?.label}?
                        </AlertDialogTitle>
                        <AlertDialogDescription>{busy ? "Waiting for the storage operation to complete…" : "Your system’s Polkit authentication agent will ask for administrator authorization."}</AlertDialogDescription>
                    </AlertDialogHeader>
                    <AlertDialogFooter>
                        <AlertDialogCancel disabled={busy}>Cancel</AlertDialogCancel>
                        <AlertDialogAction
                            disabled={busy || !target}
                            onClick={() => {
                                if (target) void apply(target);
                            }}
                        >
                            {target?.managed ? "Unmount" : "Mount"}
                        </AlertDialogAction>
                    </AlertDialogFooter>
                </AlertDialogContent>
            </AlertDialog>
        </section>
    );
}
