import { useEffect, useState } from "react";

import { toast } from "sonner";

import FileBrowser from "@/components/file-browser";
import { api, errorMessage, type Launch } from "@/lib/api";

export default function App() {
    const [launch, setLaunch] = useState<Launch | null>(null);

    useEffect(() => {
        api.launch()
            .then(setLaunch)
            .catch((error) => toast.error(errorMessage(error)));
    }, []);

    return <div className="h-full overflow-hidden text-sm text-foreground">{launch && <FileBrowser launch={launch} />}</div>;
}
