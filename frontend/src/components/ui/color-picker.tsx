import {
  type ColorPickerAreaProps,
  type ColorPickerAreaThumbProps,
  type ColorPickerChannelInputProps,
  type ColorPickerChannelSliderProps,
  type ColorPickerContentProps,
  type ColorPickerControlProps,
  type ColorPickerEyeDropperTriggerProps,
  ColorPicker as ColorPickerPrimitive,
  type ColorPickerRootProps,
  type ColorPickerSwatchProps,
  type ColorPickerTransparencyGridProps,
  type ColorPickerTriggerProps,
  type ColorPickerViewProps,
  parseColor,
} from "@ark-ui/react/color-picker"
import { Portal } from "@ark-ui/react/portal"
import { cn } from "cn"
import { Pipette } from "lucide-react"
import type * as React from "react"
import { buttonVariants } from "@/components/ui/button"

/// Parse a CSS color into a Color object, matching the shadcn.io component.
function toColor(value: string) {
  try {
    return parseColor(value)
  } catch {
    return parseColor("#000000")
  }
}

export type ColorPickerProps = Omit<
  ColorPickerRootProps,
  "value" | "defaultValue"
> & {
  value?: string
  defaultValue?: string
}

/// Root of the color picker: a hex input with a swatch and popover controls.
export function ColorPicker({
  className,
  value,
  defaultValue,
  ...props
}: ColorPickerProps) {
  return (
    <ColorPickerPrimitive.Root
      data-slot="color-picker"
      className={cn("flex w-full min-w-0 flex-col gap-2", className)}
      {...(value !== undefined && { value: toColor(value) })}
      {...(defaultValue !== undefined && {
        defaultValue: toColor(defaultValue),
      })}
      {...props}
    />
  )
}

/// Lays out the swatch trigger and hex input.
export function ColorPickerControl({
  className,
  ...props
}: ColorPickerControlProps) {
  return (
    <ColorPickerPrimitive.Control
      data-slot="color-picker-control"
      className={cn("flex w-full", className)}
      {...props}
    />
  )
}

/// Button that opens the color area popover.
export function ColorPickerTrigger({
  className,
  ...props
}: ColorPickerTriggerProps) {
  return (
    <ColorPickerPrimitive.Trigger
      data-slot="color-picker-trigger"
      className={cn("inline-flex items-center justify-center", className)}
      {...props}
    />
  )
}

export type ColorPickerSwatchPreviewProps = React.ComponentProps<"div"> & {
  size?: string
}

/// The current color as a round swatch with a transparency grid.
export function ColorPickerSwatchPreview({
  className,
  size = "1rem",
  style,
  ...props
}: ColorPickerSwatchPreviewProps) {
  return (
    <div
      data-slot="color-picker-swatch-preview"
      className={cn(
        "relative inline-flex size-4 shrink-0 overflow-hidden rounded-full border border-border",
        className,
      )}
      style={{ "--size": size, ...style } as React.CSSProperties}
      {...props}
    >
      <ColorPickerPrimitive.TransparencyGrid />
      <ColorPickerPrimitive.ValueSwatch className="relative size-full rounded-full" />
    </div>
  )
}

export type ColorPickerInputProps = Omit<
  ColorPickerChannelInputProps,
  "channel"
> & {
  channel?: ColorPickerChannelInputProps["channel"]
}

/// Text field editing the hex value (or another channel).
export function ColorPickerInput({
  channel = "hex",
  className,
  ...props
}: ColorPickerInputProps) {
  return (
    <ColorPickerPrimitive.ChannelInput
      data-slot="color-picker-input"
      channel={channel}
      className={cn("font-mono uppercase", className)}
      {...props}
    />
  )
}

/// Popover content holding the area, sliders, and presets.
export function ColorPickerContent({
  className,
  ...props
}: ColorPickerContentProps) {
  return (
    <Portal>
      <ColorPickerPrimitive.Positioner className="z-50">
        <ColorPickerPrimitive.Content
          data-slot="color-picker-content"
          className={cn(
            "flex w-64 flex-col gap-3 rounded-lg bg-popover p-3 text-popover-foreground shadow-md ring-1 ring-foreground/10 outline-none",
            className,
          )}
          {...props}
        />
      </ColorPickerPrimitive.Positioner>
    </Portal>
  )
}

/// The two-dimensional saturation/brightness area.
export function ColorPickerArea({
  className,
  children,
  ...props
}: ColorPickerAreaProps) {
  return (
    <ColorPickerPrimitive.Area
      data-slot="color-picker-area"
      className={cn(
        "relative h-40 w-full touch-none overflow-hidden rounded-md select-none",
        className,
      )}
      {...props}
    >
      {/* The gradient lives on the background part for the hsl/hsb formats. */}
      <ColorPickerPrimitive.AreaBackground
        data-slot="color-picker-area-background"
        style={{ position: "absolute", inset: 0 }}
      />
      {children}
    </ColorPickerPrimitive.Area>
  )
}

/// The draggable thumb inside the color area.
export function ColorPickerAreaThumb({
  className,
  ...props
}: ColorPickerAreaThumbProps) {
  return (
    <ColorPickerPrimitive.AreaThumb
      data-slot="color-picker-area-thumb"
      className={cn(
        "size-4 rounded-full border-2 border-white shadow-md outline-none focus-visible:ring-2 focus-visible:ring-ring",
        className,
      )}
      {...props}
    />
  )
}

/// Groups the controls for the active color format.
export function ColorPickerView({ className, ...props }: ColorPickerViewProps) {
  return (
    <ColorPickerPrimitive.View
      data-slot="color-picker-view"
      className={cn("flex flex-col gap-2", className)}
      {...props}
    />
  )
}

/// A channel slider with track and thumb.
export function ColorPickerSlider({
  className,
  children,
  ...props
}: ColorPickerChannelSliderProps) {
  return (
    <ColorPickerPrimitive.ChannelSlider
      data-slot="color-picker-slider"
      className={cn(
        "relative flex h-4 w-full touch-none items-center select-none",
        className,
      )}
      {...props}
    >
      {children}
      <ColorPickerPrimitive.ChannelSliderTrack
        data-slot="color-picker-slider-track"
        className="h-2 w-full rounded-full"
      />
      <ColorPickerPrimitive.ChannelSliderThumb
        data-slot="color-picker-slider-thumb"
        className="size-4 -translate-x-1/2 -translate-y-1/2 rounded-full border-2 border-white shadow-md outline-none focus-visible:ring-2 focus-visible:ring-ring"
      />
    </ColorPickerPrimitive.ChannelSlider>
  )
}

/// Checkerboard shown behind translucent colors.
export function ColorPickerTransparencyGrid({
  className,
  ...props
}: ColorPickerTransparencyGridProps) {
  return (
    <ColorPickerPrimitive.TransparencyGrid
      data-slot="color-picker-transparency-grid"
      className={cn("rounded-full", className)}
      {...props}
    />
  )
}

/// Button that samples a color from the screen when the browser supports it.
export function ColorPickerEyeDropperTrigger({
  className,
  children,
  ...props
}: ColorPickerEyeDropperTriggerProps) {
  return (
    <ColorPickerPrimitive.EyeDropperTrigger
      data-slot="color-picker-eye-dropper-trigger"
      className={cn(
        buttonVariants({ variant: "outline", size: "icon-sm" }),
        className,
      )}
      {...props}
    >
      {children ?? <Pipette />}
    </ColorPickerPrimitive.EyeDropperTrigger>
  )
}

/// A preset color swatch.
export function ColorPickerSwatch({
  className,
  ...props
}: ColorPickerSwatchProps) {
  return (
    <ColorPickerPrimitive.Swatch
      data-slot="color-picker-swatch"
      className={cn("size-6 shrink-0 rounded-md border", className)}
      {...props}
    />
  )
}

export { parseColor }
