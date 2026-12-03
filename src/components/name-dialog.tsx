import { type FormEvent, useState } from "react";

import { Button } from "@/components/ui/button";
import { Dialog, DialogClose, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { errorMessage } from "@/lib/api";

interface NameDialogProps {
    title: string;
    description: string;
    action: string;
    initial: string;
    onSubmit: (name: string) => Promise<void>;
    onClose: () => void;
}

export function NameDialog({ title, description, action, initial, onSubmit, onClose }: NameDialogProps) {
    const [name, setName] = useState(initial);
    const [error, setError] = useState<string | null>(null);
    const [pending, setPending] = useState(false);

    const submit = async (event: FormEvent) => {
        event.preventDefault();
        if (name.trim() === "" || name === "." || name === ".." || name.includes("/")) {
            setError("Enter a single file or directory name");
            return;
        }
        setPending(true);
        try {
            await onSubmit(name);
            onClose();
        } catch (failure) {
            setError(errorMessage(failure));
        } finally {
            setPending(false);
        }
    };

    return (
        <Dialog open onOpenChange={(open) => !open && onClose()}>
            <DialogContent>
                <form onSubmit={submit} className="grid gap-4">
                    <DialogHeader>
                        <DialogTitle>{title}</DialogTitle>
                        <DialogDescription>{description}</DialogDescription>
                    </DialogHeader>
                    <div className="grid gap-2">
                        <Input
                            autoFocus
                            aria-label="Name"
                            placeholder="Name"
                            value={name}
                            aria-invalid={error !== null}
                            onChange={(event) => {
                                setName(event.target.value);
                                setError(null);
                            }}
                            onFocus={(event) => {
                                // Select the name without its extension, as most file managers do.
                                const dot = event.target.value.lastIndexOf(".");
                                event.target.setSelectionRange(0, dot > 0 ? dot : event.target.value.length);
                            }}
                        />
                        {error && <p className="text-xs text-destructive">{error}</p>}
                    </div>
                    <DialogFooter>
                        <DialogClose render={<Button variant="outline" type="button" />}>Cancel</DialogClose>
                        <Button type="submit" disabled={pending}>
                            {action}
                        </Button>
                    </DialogFooter>
                </form>
            </DialogContent>
        </Dialog>
    );
}
