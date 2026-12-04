import { useEffect, useState } from "react";

import { IconCheck, IconDeviceDesktop, IconMoon, IconSun } from "@tabler/icons-react";

import { useSettings } from "@/components/settings-provider";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Label } from "@/components/ui/label";
import { Separator } from "@/components/ui/separator";
import { Switch } from "@/components/ui/switch";
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { ACCENTS } from "@/lib/accent";
import { type Accent, api, errorMessage, type Theme } from "@/lib/api";
import { cn } from "@/lib/utils";

export function SettingsDialog({ onClose }: { onClose: () => void }) {
    const { settings, update, resolvedTheme } = useSettings();
    const [isDefault, setIsDefault] = useState(false);
    const [checkingDefault, setCheckingDefault] = useState(true);
    const [settingDefault, setSettingDefault] = useState(false);
    const [defaultError, setDefaultError] = useState("");

    useEffect(() => {
        let cancelled = false;
        api.isDefaultFileManager()
            .then((value) => {
                if (!cancelled) setIsDefault(value);
            })
            .catch((error) => {
                if (!cancelled) setDefaultError(errorMessage(error));
            })
            .finally(() => {
                if (!cancelled) setCheckingDefault(false);
            });
        return () => {
            cancelled = true;
        };
    }, []);

    const makeDefault = async () => {
        setSettingDefault(true);
        setDefaultError("");
        try {
            await api.setDefaultFileManager();
            setIsDefault(true);
        } catch (error) {
            setDefaultError(errorMessage(error));
        } finally {
            setSettingDefault(false);
        }
    };

    return (
        <Dialog open onOpenChange={(open) => !open && onClose()}>
            <DialogContent className="max-h-[calc(100dvh-2rem)] overflow-y-auto sm:max-w-md">
                <DialogHeader>
                    <DialogTitle>Settings</DialogTitle>
                    <DialogDescription>Adjust the appearance, file view, and Linux desktop integration.</DialogDescription>
                </DialogHeader>
                <div className="grid gap-5">
                    <div className="flex items-center justify-between gap-4">
                        <Label>Theme</Label>
                        <ToggleGroup
                            variant="outline"
                            size="sm"
                            value={[settings.theme]}
                            onValueChange={(value) => {
                                const theme = value[0] as Theme | undefined;
                                if (theme) update({ theme });
                            }}
                        >
                            <ToggleGroupItem value="system" aria-label="System">
                                <IconDeviceDesktop />
                                System
                            </ToggleGroupItem>
                            <ToggleGroupItem value="light" aria-label="Light">
                                <IconSun />
                                Light
                            </ToggleGroupItem>
                            <ToggleGroupItem value="dark" aria-label="Dark">
                                <IconMoon />
                                Dark
                            </ToggleGroupItem>
                        </ToggleGroup>
                    </div>
                    <div className="grid gap-3">
                        <div className="flex items-center justify-between">
                            <Label>Accent color</Label>
                            <span className="text-xs text-muted-foreground">{ACCENTS[settings.accent].label}</span>
                        </div>
                        <ToggleGroup
                            aria-label="Accent color"
                            className="flex-wrap"
                            value={[settings.accent]}
                            onValueChange={(value) => {
                                const accent = value[0] as Accent | undefined;
                                if (accent) update({ accent });
                            }}
                        >
                            {(Object.keys(ACCENTS) as Accent[]).map((accent) => (
                                <Tooltip key={accent}>
                                    <TooltipTrigger render={<ToggleGroupItem value={accent} aria-label={ACCENTS[accent].label} className="size-8 rounded-full p-0" />}>
                                        <span className={cn("flex size-5 items-center justify-center rounded-full text-white ring-offset-2 ring-offset-background transition-shadow", settings.accent === accent && "ring-2 ring-foreground/60")} style={{ background: ACCENTS[accent][resolvedTheme] }}>
                                            {settings.accent === accent && <IconCheck className="size-3!" stroke={3} />}
                                        </span>
                                    </TooltipTrigger>
                                    <TooltipContent>{ACCENTS[accent].label}</TooltipContent>
                                </Tooltip>
                            ))}
                        </ToggleGroup>
                        <p className="text-xs leading-relaxed text-muted-foreground">Used for directories, the selection and other highlights.</p>
                    </div>
                    <Separator />
                    <div className="flex items-center justify-between gap-4">
                        <Label htmlFor="hidden-files">Show hidden files</Label>
                        <Switch id="hidden-files" checked={settings.showHidden} onCheckedChange={(showHidden) => update({ showHidden })} />
                    </div>
                    <Separator />
                    <div className="grid gap-2">
                        <div className="flex items-center justify-between gap-4">
                            <Label htmlFor="default-file-manager">Default file manager</Label>
                            <Button id="default-file-manager" type="button" variant="outline" size="sm" disabled={checkingDefault || settingDefault || isDefault} onClick={makeDefault}>
                                {isDefault ? (
                                    <>
                                        <IconCheck /> Already default
                                    </>
                                ) : settingDefault ? (
                                    "Setting…"
                                ) : checkingDefault ? (
                                    "Checking…"
                                ) : (
                                    "Set as default"
                                )}
                            </Button>
                        </div>
                        <p className="text-xs text-muted-foreground">Open local folders in FrostNova from other applications.</p>
                        {defaultError && (
                            <p role="alert" className="break-words text-xs text-destructive">
                                {defaultError}
                            </p>
                        )}
                    </div>
                </div>
            </DialogContent>
        </Dialog>
    );
}
