import { type FormEvent, type ReactNode, useCallback, useEffect, useState } from "react";

import { IconDeviceSdCard, IconNetwork, IconPlayerEject, IconPlus, IconRefresh } from "@tabler/icons-react";
import { toast } from "sonner";

import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";
import { api, errorMessage, type NetworkDrive, type NetworkDriveStatus, type StorageVolume } from "@/lib/api";

export function StorageVolumes({ root, onVisit, onUnmount }: { root: ReactNode; onVisit: (path: string) => void; onUnmount: (path: string) => void }) {
    const [volumes, setVolumes] = useState<StorageVolume[]>([]);
    const [drives, setDrives] = useState<NetworkDriveStatus[]>([]);
    const [volumeError, setVolumeError] = useState<string | null>(null);
    const [driveError, setDriveError] = useState<string | null>(null);
    const [busy, setBusy] = useState(false);
    const [adding, setAdding] = useState(false);
    const [formError, setFormError] = useState<string | null>(null);
    const [name, setName] = useState("");
    const [source, setSource] = useState("");
    const [username, setUsername] = useState("");
    const [signIn, setSignIn] = useState<NetworkDrive | null>(null);
    const [protocol, setProtocol] = useState<NetworkDrive["protocol"]>("nfs");
    const refresh = useCallback(async () => {
        await Promise.all([
            api
                .storageVolumes()
                .then((value) => {
                    setVolumes(value);
                    setVolumeError(null);
                })
                .catch((error) => setVolumeError(errorMessage(error))),
            api
                .networkDrives()
                .then((value) => {
                    setDrives(value);
                    setDriveError(null);
                })
                .catch((error) => setDriveError(errorMessage(error))),
        ]);
    }, []);
    useEffect(() => {
        void refresh();
        const timer = window.setInterval(() => void refresh(), 4000);
        return () => window.clearInterval(timer);
    }, [refresh]);

    const changeMount = async (change: () => Promise<string>, unmount: boolean) => {
        setBusy(true);
        try {
            const path = await change();
            if (unmount) onUnmount(path);
            else onVisit(path);
        } catch (error) {
            toast.error(errorMessage(error));
        } finally {
            await refresh();
            setBusy(false);
        }
    };

    const localMount = (volume: StorageVolume, unmount: boolean) =>
        changeMount(async () => {
            await api.storageMount(volume.uuid, unmount);
            return unmount && volume.mountpoint ? volume.mountpoint : `/var/frostnova/mnt/${volume.uuid}`;
        }, unmount);

    const add = async (event: FormEvent<HTMLFormElement>) => {
        event.preventDefault();
        if (busy) return;
        setBusy(true);
        setFormError(null);
        try {
            await api.addNetworkDrive({ name, protocol, source, username: protocol === "cifs" ? username : "" });
            setAdding(false);
            setName("");
            setSource("");
            setUsername("");
            await refresh();
        } catch (error) {
            setFormError(errorMessage(error));
        } finally {
            setBusy(false);
        }
    };

    return (
        <>
            <section className="mt-2 flex flex-col gap-0.5 border-t pt-2" aria-label="File system and connected drives">
                <div className="flex items-center justify-between px-2">
                    <span className="text-xs font-medium text-muted-foreground">File Systems</span>
                    <Button variant="ghost" size="icon-xs" title="Refresh drives" aria-label="Refresh drives" onClick={() => void refresh()}>
                        <IconRefresh />
                    </Button>
                </div>
                {root}
                {volumeError && <p className="px-2 py-1 text-xs text-muted-foreground">{volumeError}</p>}
                {volumes.map((volume) => (
                    <div key={volume.uuid} className="flex items-center">
                        <Button
                            variant="ghost"
                            className="min-w-0 flex-1 justify-start font-normal"
                            title={`${volume.label} · ${volume.filesystem} · ${volume.mountpoint ?? volume.path}`}
                            disabled={busy}
                            data-drop-path={volume.mountpoint ?? undefined}
                            onClick={() => (volume.mountpoint ? onVisit(volume.mountpoint) : void localMount(volume, false))}
                        >
                            <IconDeviceSdCard className="text-brand" />
                            <span className="truncate">{volume.label}</span>
                        </Button>
                        {volume.managed && (
                            <Button variant="ghost" size="icon-sm" title={`Unmount ${volume.label}`} aria-label={`Unmount ${volume.label}`} disabled={busy} onClick={() => void localMount(volume, true)}>
                                <IconPlayerEject />
                            </Button>
                        )}
                    </div>
                ))}
            </section>
            <section className="mt-2 flex flex-col gap-0.5 border-t pt-2" aria-label="Network drives">
                <span className="px-2 py-1 text-xs font-medium text-muted-foreground">Network Drives</span>
                {driveError && <p className="px-2 py-1 text-xs text-muted-foreground">{driveError}</p>}
                {drives.map(({ drive, mountpoint, mounted }) => (
                    <div key={mountpoint} className="flex items-center">
                        <Button
                            variant="ghost"
                            className="min-w-0 flex-1 justify-start font-normal"
                            title={drive.source}
                            disabled={busy}
                            data-drop-path={mounted ? mountpoint : undefined}
                            onClick={() => {
                                if (mounted) onVisit(mountpoint);
                                else if (drive.username) setSignIn(drive);
                                else void changeMount(() => api.networkDriveMount(drive, false), false);
                            }}
                        >
                            <IconNetwork className="text-brand" />
                            <span className="truncate">{drive.name}</span>
                        </Button>
                        {mounted && (
                            <Button variant="ghost" size="icon-sm" title={`Unmount ${drive.name}`} aria-label={`Unmount ${drive.name}`} disabled={busy} onClick={() => void changeMount(() => api.networkDriveMount(drive, true), true)}>
                                <IconPlayerEject />
                            </Button>
                        )}
                    </div>
                ))}
                <Button
                    variant="ghost"
                    className="justify-start font-normal"
                    disabled={busy}
                    onClick={() => {
                        setFormError(null);
                        setAdding(true);
                    }}
                >
                    <IconPlus />
                    Add Network Drive
                </Button>
            </section>
            <Dialog
                open={adding}
                onOpenChange={(open) => {
                    if (!busy) setAdding(open);
                }}
            >
                <DialogContent showCloseButton={!busy}>
                    <DialogHeader>
                        <DialogTitle>Add Network Drive</DialogTitle>
                        <DialogDescription>Enter a share address manually. Select the saved drive in the sidebar to mount it.</DialogDescription>
                    </DialogHeader>
                    <form className="grid gap-4" onSubmit={(event) => void add(event)}>
                        <div className="grid gap-2">
                            <Label htmlFor="drive-name">Name</Label>
                            <Input id="drive-name" required maxLength={200} value={name} disabled={busy} onChange={(event) => setName(event.target.value)} />
                        </div>
                        <ToggleGroup
                            aria-label="Protocol"
                            value={[protocol]}
                            disabled={busy}
                            onValueChange={(value) => {
                                if (value[0] === "nfs" || value[0] === "cifs") setProtocol(value[0]);
                            }}
                        >
                            <ToggleGroupItem value="nfs">NFS v4</ToggleGroupItem>
                            <ToggleGroupItem value="cifs">SMB 3</ToggleGroupItem>
                        </ToggleGroup>
                        <div className="grid gap-2">
                            <Label htmlFor="drive-source">Share address</Label>
                            <Input id="drive-source" required maxLength={512} spellCheck={false} placeholder={protocol === "nfs" ? "nas.example:/exports/files" : "//nas.example/public"} value={source} disabled={busy} onChange={(event) => setSource(event.target.value)} />
                        </div>
                        {protocol === "cifs" && (
                            <div className="grid gap-2">
                                <Label htmlFor="smb-account">Username (leave blank for guest)</Label>
                                <Input id="smb-account" placeholder="Username or DOMAIN\username" value={username} disabled={busy} onChange={(event) => setUsername(event.target.value)} />
                            </div>
                        )}
                        {formError && (
                            <p role="alert" className="text-destructive">
                                {formError}
                            </p>
                        )}
                        <DialogFooter>
                            <Button type="button" variant="outline" disabled={busy} onClick={() => setAdding(false)}>
                                Cancel
                            </Button>
                            <Button type="submit" disabled={busy}>
                                {busy ? "Adding…" : "Add Drive"}
                            </Button>
                        </DialogFooter>
                    </form>
                </DialogContent>
            </Dialog>
            {signIn && (
                <Dialog
                    open
                    onOpenChange={(open) => {
                        if (!open) setSignIn(null);
                    }}
                >
                    <DialogContent>
                        <DialogHeader>
                            <DialogTitle>Connect to {signIn.name}</DialogTitle>
                            <DialogDescription>
                                {signIn.username} · {signIn.source}
                            </DialogDescription>
                        </DialogHeader>
                        <form
                            autoComplete="off"
                            className="grid gap-4"
                            onSubmit={(event) => {
                                event.preventDefault();
                                const password = new FormData(event.currentTarget).get("password");
                                if (typeof password !== "string" || busy) return;
                                const drive = signIn;
                                setSignIn(null);
                                void changeMount(() => api.networkDriveMount(drive, false, password), false);
                            }}
                        >
                            <Label htmlFor="smb-password">SMB password</Label>
                            <Input id="smb-password" name="password" type="password" required autoFocus />
                            <DialogFooter>
                                <Button type="button" variant="outline" onClick={() => setSignIn(null)}>
                                    Cancel
                                </Button>
                                <Button type="submit">Connect</Button>
                            </DialogFooter>
                        </form>
                    </DialogContent>
                </Dialog>
            )}
        </>
    );
}
