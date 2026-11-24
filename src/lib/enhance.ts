import type { HighlightRule } from './types'

/**
 * 串口日志增强层：按正则给可见文本染色。
 *
 * 只对普通文本片段套用高亮规则，绝不碰转义序列，避免破坏设备自带的颜色。
 * 时间戳不在这里处理 —— 它必须是独立通道（见 TerminalView 的左侧时间戳列），
 * 否则会被设备的 \r、光标定位和整行重绘覆盖掉。
 *
 * 全屏 TUI（vi/top/htop）会切换 alt screen 或移动光标，此时必须原样透传，
 * 否则注入的转义字符会画到程序界面上。这个判断在 TerminalView 里做。
 */

export interface CompiledRule {
  regex: RegExp
  open: string
  close: string
}

const MAX_HIGHLIGHT_LINE = 2000
const MAX_SPANS = 200
const FG_DEFAULT = '\x1b[39m'

export function compileRules(rules: HighlightRule[]): CompiledRule[] {
  const compiled: CompiledRule[] = []
  for (const rule of rules) {
    if (!rule.enabled || !rule.pattern) continue
    let regex: RegExp
    try {
      regex = new RegExp(rule.pattern, 'gi')
    } catch {
      continue
    }
    const rgb = hexToRgb(rule.color)
    if (!rgb) continue
    compiled.push({
      regex,
      open: `\x1b[${rule.bold ? '1;' : ''}38;2;${rgb[0]};${rgb[1]};${rgb[2]}m`,
      close: rule.bold ? '\x1b[22m\x1b[39m' : FG_DEFAULT,
    })
  }
  return compiled
}

function hexToRgb(hex: string): [number, number, number] | null {
  let value = hex.trim().replace('#', '')
  if (value.length === 3) {
    value = value
      .split('')
      .map((c) => c + c)
      .join('')
  }
  if (!/^[0-9a-fA-F]{6}$/.test(value)) return null
  return [
    parseInt(value.slice(0, 2), 16),
    parseInt(value.slice(2, 4), 16),
    parseInt(value.slice(4, 6), 16),
  ]
}

interface Segment {
  text: string
  escape: boolean
}

/** 把一行拆成「转义序列」和「普通文本」，保证染色不会破坏 ANSI 控制码 */
export function splitAnsi(line: string): Segment[] {
  const segments: Segment[] = []
  let index = 0
  let textStart = 0
  const pushText = (end: number) => {
    if (end > textStart) {
      segments.push({ text: line.slice(textStart, end), escape: false })
    }
  }
  while (index < line.length) {
    if (line.charCodeAt(index) !== 0x1b) {
      index += 1
      continue
    }
    pushText(index)
    const start = index
    index += 1
    const kind = line[index]
    if (kind === '[') {
      index += 1
      while (index < line.length) {
        const code = line.charCodeAt(index)
        index += 1
        if (code >= 0x40 && code <= 0x7e) break
      }
    } else if (kind === ']') {
      index += 1
      while (index < line.length) {
        if (line[index] === '\x07') {
          index += 1
          break
        }
        if (line[index] === '\x1b' && line[index + 1] === '\\') {
          index += 2
          break
        }
        index += 1
      }
    } else {
      index += 1
    }
    segments.push({ text: line.slice(start, index), escape: true })
    textStart = index
  }
  pushText(line.length)
  return segments
}

/** 去掉转义与控制字符，用于提示符识别 */
export function stripAnsi(text: string): string {
  let out = ''
  for (const segment of splitAnsi(text)) {
    if (segment.escape) continue
    out += segment.text.replace(/[\x00-\x08\x0b\x0c\x0e-\x1f\x7f]/g, '')
  }
  return out
}

export function highlightText(text: string, rules: CompiledRule[]): string {
  if (!rules.length || !text || text.length > MAX_HIGHLIGHT_LINE) return text
  const spans: { from: number; to: number; rule: CompiledRule }[] = []
  for (const rule of rules) {
    rule.regex.lastIndex = 0
    let match: RegExpExecArray | null
    let guard = 0
    while ((match = rule.regex.exec(text)) !== null && guard++ < MAX_SPANS) {
      if (!match[0]) {
        rule.regex.lastIndex += 1
        continue
      }
      const from = match.index
      const to = from + match[0].length
      if (!spans.some((span) => from < span.to && to > span.from)) {
        spans.push({ from, to, rule })
        if (spans.length >= MAX_SPANS) break
      }
    }
  }
  if (spans.length === 0) return text
  spans.sort((a, b) => a.from - b.from)
  let out = ''
  let position = 0
  for (const span of spans) {
    out +=
      text.slice(position, span.from) +
      span.rule.open +
      text.slice(span.from, span.to) +
      span.rule.close
    position = span.to
  }
  return out + text.slice(position)
}

/** 找到结尾处不完整的转义序列，跨 chunk 时先扣住，避免被当成普通文本染色 */
export function findIncompleteEscape(text: string): number {
  const escape = text.lastIndexOf('\x1b')
  if (escape < 0) return -1
  const rest = text.slice(escape)
  if (rest.length === 1) return escape
  const kind = rest[1]
  if (kind === '[') {
    for (let i = 2; i < rest.length; i += 1) {
      const code = rest.charCodeAt(i)
      if (code >= 0x40 && code <= 0x7e) return -1
      if (code < 0x20 || code > 0x3f) return -1
    }
    return escape
  }
  if (kind === ']') {
    if (rest.includes('\x07')) return -1
    if (rest.includes('\x1b\\')) return -1
    return escape
  }
  return rest.length >= 2 ? -1 : escape
}

function renderLine(line: string, rules: CompiledRule[]): string {
  const segments = splitAnsi(line)
  let out = ''
  for (const segment of segments) {
    if (segment.escape) {
      out += segment.text
      continue
    }
    out += highlightText(segment.text, rules)
  }
  return out
}

/**
 * ANSI 感知的染色。按行缓冲：整行到齐后再跑正则，避免串口分块把
 * `20:20:30:135` 这类 token 切断导致同一格式时高亮时不亮。
 * 行尾最多压 TAIL_IDLE 时间（由 TerminalView 空闲刷新），
 * 只有 \r 的进度条会按 \r 切段吐出，不会一直憋着。
 */
const MAX_TAIL = 4096

export class LogEnhancer {
  /** 当前行尚未输出的部分：等换行或空闲刷新时再染色输出 */
  private tail = ''
  /** 结尾处不完整的转义序列，等下一块补齐 */
  private pendingEscape = ''

  reset() {
    this.tail = ''
    this.pendingEscape = ''
  }

  hasTail(): boolean {
    return this.tail.length > 0
  }

  /** 取出并染色当前行尾（提示符、空闲刷新、切换模式前调用） */
  takeTail(rules: CompiledRule[]): string {
    if (!this.tail) return ''
    const text = this.tail
    this.tail = ''
    return renderLine(text, rules)
  }

  push(text: string, rules: CompiledRule[]): string {
    if (!text) return ''
    // 顺序必须是：行尾文本 → 未完成的转义序列 → 新数据
    // （转义序列是在行尾之后才出现的，拼反会把 SGR 参数漏成可见字符）
    let buffer = this.tail + this.pendingEscape + text
    this.pendingEscape = ''
    this.tail = ''

    const incomplete = findIncompleteEscape(buffer)
    if (incomplete >= 0) {
      this.pendingEscape = buffer.slice(incomplete)
      buffer = buffer.slice(0, incomplete)
    }

    let out = ''
    while (true) {
      const newline = buffer.indexOf('\n')
      if (newline < 0) break
      out += renderLine(buffer.slice(0, newline + 1), rules)
      buffer = buffer.slice(newline + 1)
    }

    // 进度条只发 \r：把最后一个 \r 之前的内容先输出，避免一直攒着
    const cr = buffer.lastIndexOf('\r')
    if (cr >= 0) {
      out += renderLine(buffer.slice(0, cr + 1), rules)
      buffer = buffer.slice(cr + 1)
    }

    // 超长且没有换行的行不要无限缓存
    if (buffer.length > MAX_TAIL) {
      const keep = 256
      out += renderLine(buffer.slice(0, buffer.length - keep), rules)
      buffer = buffer.slice(buffer.length - keep)
    }

    this.tail = buffer
    return out
  }
}
