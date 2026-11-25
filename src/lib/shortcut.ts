/** 快捷键统一存成 "Ctrl+Shift+K" 这样的文本，匹配时比较主键 + 修饰键 */

export const DEFAULT_SEARCH_SHORTCUT = 'Ctrl+F'
export const DEFAULT_FOCUS_SEND_SHORTCUT = 'Alt+S'

export interface ParsedShortcut {
  ctrl: boolean
  alt: boolean
  shift: boolean
  /** 归一化后的主键：字母大写、F1~F12 原样 */
  key: string
}

function normalizeKey(key: string): string | null {
  if (/^[a-zA-Z]$/.test(key)) return key.toUpperCase()
  if (/^[0-9]$/.test(key)) return key
  if (/^F([1-9]|1[0-2])$/i.test(key)) return key.toUpperCase()
  return null
}

/** 优先 event.key；Shift 数字、非英文布局取不到时退回物理键位 */
function eventKey(event: KeyboardEvent): string | null {
  const direct = normalizeKey(event.key)
  if (direct) return direct
  if (/^Key[A-Z]$/.test(event.code)) return event.code.slice(3)
  if (/^Digit[0-9]$/.test(event.code)) return event.code.slice(5)
  if (/^F([1-9]|1[0-2])$/.test(event.code)) return event.code
  return null
}

export function parseShortcut(
  value: string | null | undefined,
): ParsedShortcut | null {
  if (!value) return null
  const parts = value
    .split('+')
    .map((part) => part.trim())
    .filter(Boolean)
  if (parts.length < 2) return null
  const key = normalizeKey(parts[parts.length - 1])
  if (!key) return null

  const parsed: ParsedShortcut = { ctrl: false, alt: false, shift: false, key }
  for (const part of parts.slice(0, -1)) {
    switch (part.toLowerCase()) {
      case 'ctrl':
      case 'control':
        parsed.ctrl = true
        break
      case 'alt':
        parsed.alt = true
        break
      case 'shift':
        parsed.shift = true
        break
      default:
        return null
    }
  }
  // 只认带 Ctrl / Alt 的组合，避免单键抢走终端输入
  if (!parsed.ctrl && !parsed.alt) return null
  return parsed
}

export function formatShortcut(parsed: ParsedShortcut): string {
  return [
    parsed.ctrl && 'Ctrl',
    parsed.alt && 'Alt',
    parsed.shift && 'Shift',
    parsed.key,
  ]
    .filter(Boolean)
    .join('+')
}

/** 配置读出来先过一遍，非法值回退默认 */
export function normalizeShortcut(
  value: string | null | undefined,
  fallback: string,
): string {
  const parsed = parseShortcut(value)
  return parsed ? formatShortcut(parsed) : fallback
}

export function matchesShortcut(
  event: KeyboardEvent,
  shortcut: string,
): boolean {
  const parsed = parseShortcut(shortcut)
  if (!parsed) return false
  return (
    eventKey(event) === parsed.key &&
    event.ctrlKey === parsed.ctrl &&
    event.altKey === parsed.alt &&
    event.shiftKey === parsed.shift &&
    !event.metaKey
  )
}

export type ShortcutCapture =
  /** 只按了修饰键，继续等主键 */
  | { kind: 'wait' }
  | { kind: 'invalid'; reason: string }
  | { kind: 'ok'; shortcut: string }

export function captureShortcut(event: KeyboardEvent): ShortcutCapture {
  if (['Control', 'Alt', 'Shift', 'Meta'].includes(event.key)) {
    return { kind: 'wait' }
  }
  if (!event.ctrlKey && !event.altKey) {
    return { kind: 'invalid', reason: '需要 Ctrl 或 Alt' }
  }
  const key = eventKey(event)
  if (!key) {
    return { kind: 'invalid', reason: '只支持字母、数字或 F1–F12' }
  }
  if (key === 'Tab' && event.ctrlKey) {
    return { kind: 'invalid', reason: 'Ctrl+Tab 已用于切换会话' }
  }
  const shortcut = formatShortcut({
    ctrl: event.ctrlKey,
    alt: event.altKey,
    shift: event.shiftKey,
    key,
  })
  if (/^Ctrl\+[1-9]$/.test(shortcut)) {
    return { kind: 'invalid', reason: `${shortcut} 已用于快捷命令` }
  }
  return { kind: 'ok', shortcut }
}
