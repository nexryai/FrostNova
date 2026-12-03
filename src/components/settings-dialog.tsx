import { IconCheck, IconDeviceDesktop, IconMoon, IconSun } from "@tabler/icons-react";

import { useSettings } from "@/components/settings-provider";
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Label } from "@/components/ui/label";
import { Separator } from "@/components/ui/separator";
import { Switch } from "@/components/ui/switch";
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { ACCENTS } from "@/lib/accent";
import type { Accent, Theme } from "@/lib/api";
import { cn } from "@/lib/utils";

export function SettingsDialog({ onClose }: { onClose: () => void }) {
    const { settings, update, resolvedTheme } = useSettings();

    return (
        <Dialog open onOpenChange={(open) => !open && onClose()}>
            <DialogContent className="sm:max-w-md">
                <DialogHeader>
                    <DialogTitle>Settings</DialogTitle>
                    <DialogDescription>Adjust the appearance and the file view.</DialogDescription>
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
                </div>
            </DialogContent>
        </Dialog>
    );
}
