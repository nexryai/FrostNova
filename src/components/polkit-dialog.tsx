import { type FormEvent, useEffect, useRef, useState } from "react";

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";
import { errorMessage } from "@/lib/api";

type Prompt = { id: number; operation: string; accounts: string[]; account: string | null; question: string | null; echo: boolean; notice: string };
type Reply = { type: "choose"; index: number } | { type: "answer"; text: string } | { type: "cancel" };

export function PolkitDialog() {
    const [prompt, setPrompt] = useState<Prompt | null>(null);
    useEffect(() => {
        const subscription = listen<Prompt | null>("polkit-prompt", ({ payload }) => setPrompt(payload));
        return () => {
            void subscription.then((dispose) => dispose());
        };
    }, []);

    return prompt && <Authentication key={prompt.id} prompt={prompt} />;
}

function Authentication({ prompt }: { prompt: Prompt }) {
    const [account, setAccount] = useState("0");
    const [waiting, setWaiting] = useState(false);
    const [error, setError] = useState("");
    const responseRef = useRef<HTMLInputElement>(null);
    const choosing = prompt.question === null && prompt.accounts.length > 1;

    const reply = async (value: Reply) => {
        setError("");
        setWaiting(true);
        try {
            await invoke("polkit_reply", { id: prompt.id, reply: value });
        } catch (cause) {
            setWaiting(false);
            setError(errorMessage(cause));
        }
    };

    const submit = (event: FormEvent<HTMLFormElement>) => {
        event.preventDefault();
        if (waiting) return;
        if (choosing) {
            void reply({ type: "choose", index: Number(account) });
        } else if (prompt.question !== null) {
            const form = event.currentTarget;
            const text = new FormData(form).get("response");
            form.reset();
            if (typeof text === "string") void reply({ type: "answer", text });
        }
    };

    return (
        <Dialog open onOpenChange={(open) => !open && void reply({ type: "cancel" })}>
            <DialogContent showCloseButton={false} initialFocus={() => responseRef.current ?? true} className="max-h-[calc(100dvh-2rem)] overflow-y-auto sm:max-w-md">
                <DialogHeader>
                    <DialogTitle>Administrator authentication</DialogTitle>
                    <DialogDescription>{prompt.operation}. Polkit requires administrator permission.</DialogDescription>
                </DialogHeader>
                <form onSubmit={submit} className="grid gap-4">
                    {choosing && (
                        <div className="grid gap-2">
                            <Label>Account</Label>
                            <ToggleGroup aria-label="Administrator account" variant="outline" value={[account]} onValueChange={(values) => values[0] && setAccount(values[0])} disabled={waiting} className="max-h-36 flex-wrap overflow-y-auto">
                                {prompt.accounts.map((name, index) => (
                                    <ToggleGroupItem key={name} value={String(index)}>
                                        {name}
                                    </ToggleGroupItem>
                                ))}
                            </ToggleGroup>
                        </div>
                    )}
                    {prompt.question !== null && (
                        <div className="grid gap-2">
                            {prompt.account && <p className="text-sm text-muted-foreground">Account: {prompt.account}</p>}
                            <Label htmlFor="polkit-response">{prompt.question}</Label>
                            <Input ref={responseRef} id="polkit-response" name="response" type={prompt.echo ? "text" : "password"} autoComplete="off" maxLength={4096} disabled={waiting} />
                        </div>
                    )}
                    {prompt.notice && (
                        <p role="status" className="text-sm text-muted-foreground">
                            {prompt.notice}
                        </p>
                    )}
                    {error && (
                        <p role="alert" className="text-sm text-destructive">
                            {error}
                        </p>
                    )}
                    <DialogFooter>
                        <Button variant="outline" type="button" onClick={() => void reply({ type: "cancel" })}>
                            Cancel
                        </Button>
                        <Button type="submit" disabled={waiting || (!choosing && prompt.question === null)}>
                            {waiting || (!choosing && prompt.question === null) ? "Waiting…" : choosing ? "Continue" : "Authenticate"}
                        </Button>
                    </DialogFooter>
                </form>
            </DialogContent>
        </Dialog>
    );
}
