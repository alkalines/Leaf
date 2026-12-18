const OS_STYLES = [
  { pattern: /ubuntu/i, label: "Ubuntu", color: "#E95420" },
  { pattern: /debian/i, label: "Debian", color: "#A80030" },
  { pattern: /fedora/i, label: "Fedora", color: "#294172" },
  { pattern: /arch/i, label: "Arch", color: "#1793D1" },
  { pattern: /alpine/i, label: "Alpine", color: "#0D597F" },
  { pattern: /rocky/i, label: "Rocky", color: "#10B981" },
  { pattern: /centos/i, label: "CentOS", color: "#262577" },
  { pattern: /windows/i, label: "Windows", color: "#0078D4" },
] as const

function artworkDataUri(distribution: string): { src: string; alt: string } {
  const match = OS_STYLES.find((entry) => entry.pattern.test(distribution))
  const label = match ? match.label : "Generic"
  const color = match ? match.color : "#6B7280"
  const monogram = match ? match.label.slice(0, 2).toUpperCase() : "OS"
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32"><rect width="32" height="32" rx="4" fill="#f4f4f5"/><circle cx="16" cy="16" r="10" fill="${color}" fill-opacity="0.16"/><text x="16" y="20" text-anchor="middle" font-family="system-ui,sans-serif" font-size="11" font-weight="600" fill="${color}">${monogram}</text></svg>`

  return {
    src: `data:image/svg+xml,${encodeURIComponent(svg)}`,
    alt: match ? `${label} artwork` : "Generic operating system",
  }
}

/// Operating-system artwork for a media row: a media group override wins,
/// otherwise the distribution selects artwork automatically, falling back to
/// the generic image.
export function OsArtwork({
  distribution,
  mediaGroupArtwork,
}: {
  distribution?: string | null
  mediaGroupArtwork?: string | null
}) {
  const override = mediaGroupArtwork?.trim()
  const automatic = artworkDataUri(distribution ?? "")
  const overridden = override !== undefined && override !== ""

  return (
    <img
      src={overridden ? override : automatic.src}
      alt={overridden ? "Media group artwork" : automatic.alt}
      data-slot="os-artwork"
      className="size-8 shrink-0 rounded-sm border object-cover"
    />
  )
}
