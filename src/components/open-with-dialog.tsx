import { useEffect, useState } from "react";

import { IconAppWindow, IconLoader2, IconSnowflake, IconTerminal2 } from "@tabler/icons-react";
import { toast } from "sonner";

import { Command, CommandDialog, CommandEmpty, CommandGroup, CommandInput, CommandItem, CommandList, CommandSeparator, CommandShortcut } from "@/components/ui/command";
import { type AppChoices, type AppInfo, api, type Entry, errorMessage } from "@/lib/api";

interface OpenWithDialogProps {
    entry: Entry;
    /** Opens the item in FrostNova's own viewer or editor. */
    onBuiltIn?: () => void;
    builtInLabel?: string;
    onClose: () => void;
}

export function OpenWithDialog({ entry, onBuiltIn, builtInLabel, onClose }: OpenWithDialogProps) {
    const [choices, setChoices] = useState<AppChoices | null>(null);
    const [error, setError] = useState<string | null>(null);

    useEffect(() => {
        let cancelled = false;
        api.applicationsFor(entry.path)
            .then((choices) => {
                if (!cancelled) setChoices(choices);
            })
            .catch((error) => {
                if (!cancelled) setError(errorMessage(error));
            });
        return () => {
            cancelled = true;
        };
    }, [entry.path]);

    const open = (app: AppInfo) => {
        onClose();
        api.openWith(app.id, entry.path).catch((error) => toast.error(errorMessage(error)));
    };

    const item = (app: AppInfo) => (
        <CommandItem key={app.id} value={`${app.name} ${app.id}`} onSelect={() => open(app)}>
            {app.terminal ? <IconTerminal2 /> : <IconAppWindow />}
            <span className="truncate">{app.name}</span>
            {app.id === choices?.default ? <CommandShortcut>Default</CommandShortcut> : app.terminal ? <CommandShortcut>Terminal</CommandShortcut> : null}
        </CommandItem>
    );

    return (
        <CommandDialog open onOpenChange={(open) => !open && onClose()} title={`Open “${entry.name}” With`} description="Choose an application to open this item.">
            <Command>
                <CommandInput placeholder={`Open “${entry.name}” with…`} />
                <CommandList>
                    {error ? (
                        <div className="px-3 py-6 text-center text-sm text-destructive">{error}</div>
                    ) : !choices ? (
                        <div className="flex justify-center py-6 text-muted-foreground">
                            <IconLoader2 className="size-5 animate-spin" />
                        </div>
                    ) : (
                        <>
                            <CommandEmpty>No applications found.</CommandEmpty>
                            {onBuiltIn && (
                                <CommandGroup heading="FrostNova">
                                    <CommandItem
                                        value={`FrostNova ${builtInLabel}`}
                                        onSelect={() => {
                                            onClose();
                                            onBuiltIn();
                                        }}
                                    >
                                        <IconSnowflake className="text-brand" />
                                        {builtInLabel}
                                    </CommandItem>
                                </CommandGroup>
                            )}
                            {choices.recommended.length > 0 && <CommandGroup heading={`Recommended for ${choices.mime}`}>{choices.recommended.map(item)}</CommandGroup>}
                            {choices.others.length > 0 && (
                                <>
                                    <CommandSeparator />
                                    <CommandGroup heading="Other Applications">{choices.others.map(item)}</CommandGroup>
                                </>
                            )}
                        </>
                    )}
                </CommandList>
            </Command>
        </CommandDialog>
    );
}
