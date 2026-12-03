import { IconDeviceDesktop, IconMoon, IconSun } from "@tabler/icons-react"

import { useSettings } from "@/components/settings-provider"
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog"
import { Label } from "@/components/ui/label"
import { Separator } from "@/components/ui/separator"
import { Slider } from "@/components/ui/slider"
import { Switch } from "@/components/ui/switch"
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group"
import type { Theme } from "@/lib/api"

const MIN_OPACITY = 30

function percent(value: number | readonly number[]) {
  return Array.isArray(value) ? (value as number[])[0] : (value as number)
}

export function SettingsDialog({ onClose }: { onClose: () => void }) {
  const { settings, update } = useSettings()
  const opacity = Math.round(settings.opacity * 100)

  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent className="sm:max-w-md">
        <DialogHeader>
          <DialogTitle>Settings</DialogTitle>
          <DialogDescription>
            Adjust the window background and the file view.
          </DialogDescription>
        </DialogHeader>
        <div className="grid gap-5">
          <div className="grid gap-3">
            <div className="flex items-center justify-between">
              <Label htmlFor="opacity">Window opacity</Label>
              <span className="text-xs text-muted-foreground tabular-nums">
                {opacity}%
              </span>
            </div>
            <Slider
              id="opacity"
              min={MIN_OPACITY}
              max={100}
              step={1}
              value={[opacity]}
              onValueChange={(value) =>
                update({ opacity: percent(value) / 100 }, false)
              }
              onValueCommitted={(value) =>
                update({ opacity: percent(value) / 100 })
              }
            />
            <p className="text-xs leading-relaxed text-muted-foreground">
              Below 100%, the desktop shows through the window background. To
              blur it, enable blur in SwayFX, Hyprland or MangoWM for the app ID{" "}
              <code className="font-mono">me.nexryai.frostnova</code>.
            </p>
          </div>
          <Separator />
          <div className="flex items-center justify-between gap-4">
            <Label>Theme</Label>
            <ToggleGroup
              variant="outline"
              size="sm"
              value={[settings.theme]}
              onValueChange={(value) => {
                const theme = value[0] as Theme | undefined
                if (theme) update({ theme })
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
          <div className="flex items-center justify-between gap-4">
            <Label htmlFor="hidden-files">Show hidden files</Label>
            <Switch
              id="hidden-files"
              checked={settings.showHidden}
              onCheckedChange={(showHidden) => update({ showHidden })}
            />
          </div>
        </div>
      </DialogContent>
    </Dialog>
  )
}
