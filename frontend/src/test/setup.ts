import "@testing-library/jest-dom/vitest"
import { cleanup, configure } from "@testing-library/react"
import { afterEach, vi } from "vitest"
import { FakeSocket } from "./socket"

afterEach(() => {
  cleanup()
  FakeSocket.reset()
  vi.restoreAllMocks()
})

// A screen opens WebSockets for its live streams; without a stand-in, jsdom
// would try to dial the test origin.
globalThis.WebSocket = FakeSocket as unknown as typeof WebSocket

// Full-app route tests load the generated route tree and transform modules on
// first use; a busy parallel suite needs more than the one-second default.
configure({ asyncUtilTimeout: 10_000 })

// Radix positions a popover by measuring, and jsdom implements neither the
// observer nor the pointer capture the measurement uses. These stand-ins let a
// select open in a test; they change nothing about what the screen renders.
class ResizeObserverStub {
  observe() {}
  unobserve() {}
  disconnect() {}
}

globalThis.ResizeObserver ??=
  ResizeObserverStub as unknown as typeof ResizeObserver
Element.prototype.scrollIntoView ??= () => {}
Element.prototype.hasPointerCapture ??= () => false
Element.prototype.setPointerCapture ??= () => {}

// `next-themes` reads the color-scheme media query; jsdom has no implementation.
window.matchMedia ??= ((query: string) => ({
  matches: false,
  media: query,
  onchange: null,
  addListener: () => {},
  removeListener: () => {},
  addEventListener: () => {},
  removeEventListener: () => {},
  dispatchEvent: () => false,
})) as typeof window.matchMedia
Element.prototype.releasePointerCapture ??= () => {}
// Base UI's scroll area waits for finite animations before measuring.
Element.prototype.getAnimations ??= () => []
