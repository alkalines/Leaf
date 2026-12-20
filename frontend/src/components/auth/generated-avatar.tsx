import BoringAvatar from "boring-avatars"
import { cn } from "cn"
import { DEFAULT_BRANDING, useOptionalBranding } from "@/lib/branding"

export type GeneratedAvatarProps = {
  className?: string
  label?: string
  name: string
}

/// Lighten a `#rrggbb` color toward white, or return it unchanged when it is
/// not a six-digit hex color.
function mixWithWhite(color: string, amount: number): string {
  const match = /^#?([0-9a-f]{6})$/iu.exec(color.trim())
  if (!match?.[1]) return color

  const value = Number.parseInt(match[1], 16)
  const channels = [(value >> 16) & 0xff, (value >> 8) & 0xff, value & 0xff]
  const mixed = channels.map((part) =>
    Math.round(part + (255 - part) * amount)
      .toString(16)
      .padStart(2, "0"),
  )

  return `#${mixed.join("")}`
}

/// The deterministic Boring Avatars geometric avatar used when no uploaded
/// image exists, tinted from the installation's primary and accent colors.
export function GeneratedAvatar({
  className,
  label,
  name,
}: GeneratedAvatarProps) {
  const branding = useOptionalBranding()?.branding ?? DEFAULT_BRANDING
  const colors = [
    branding.primary_color,
    branding.accent_color,
    mixWithWhite(branding.primary_color, 0.55),
    mixWithWhite(branding.accent_color, 0.65),
  ]

  return (
    <BoringAvatar
      variant="bauhaus"
      name={name}
      colors={colors}
      size="100%"
      aria-label={label ?? name}
      className={cn("size-full", className)}
    />
  )
}
