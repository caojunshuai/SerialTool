export const BAUD_RATES = [
  1200, 2400, 4800, 9600, 19200, 38400, 57600, 115200, 230400, 460800, 921600,
  1500000, 2000000, 3000000,
]

export const DEMO_PORT = 'demo://live'

/**
 * 终端回滚行数上限。xterm 每行固定按「列数 × 12 字节」占用内存：
 * 120 列约 1.4KB/行、200 列约 2.4KB/行。
 * 默认 2 万行约 30 MB/会话；20 万行约 300 MB/会话，两个端口就是几百 MB。
 */
export const MAX_SCROLLBACK = 200_000
export const DEFAULT_SCROLLBACK = 20_000

export function clampScrollback(value: number): number {
  if (!Number.isFinite(value)) return DEFAULT_SCROLLBACK
  return Math.min(MAX_SCROLLBACK, Math.max(1_000, Math.floor(value)))
}

export function newId(prefix: string): string {
  return `${prefix}-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`
}
