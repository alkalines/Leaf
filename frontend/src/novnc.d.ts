declare module "@novnc/novnc" {
  export default class RFB {
    constructor(
      target: HTMLElement,
      url: string,
      options?: { credentials?: { password?: string } },
    )
    scaleViewport: boolean
    addEventListener(event: string, handler: () => void): void
    removeEventListener(event: string, handler: () => void): void
    focus(): void
    disconnect(): void
  }
}
