import type { AppendMode } from './types'

export function appendSuffix(append: AppendMode): string {
  switch (append) {
    case 'cr':
      return '\r'
    case 'lf':
      return '\n'
    case 'crlf':
      return '\r\n'
    default:
      return ''
  }
}

export function appendLabel(append: AppendMode): string {
  switch (append) {
    case 'cr':
      return '\\r'
    case 'lf':
      return '\\n'
    case 'crlf':
      return '\\r\\n'
    default:
      return ''
  }
}

export function formatBytes(value: number): string {
  if (value < 1024) return `${value} B`
  if (value < 1024 * 1024) return `${(value / 1024).toFixed(1)} KB`
  return `${(value / 1024 / 1024).toFixed(2)} MB`
}

export function formatNumber(value: number): string {
  return value.toLocaleString('en-US')
}

export function errorText(err: unknown): string {
  if (typeof err === 'string') return err
  if (err instanceof Error) return err.message
  return String(err)
}

export function localTimeStamp(): string {
  const d = new Date()
  const p = (n: number, w = 2) => String(n).padStart(w, '0')
  return `${p(d.getHours())}:${p(d.getMinutes())}:${p(d.getSeconds())}.${p(d.getMilliseconds(), 3)}`
}
