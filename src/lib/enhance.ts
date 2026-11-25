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

export function compileRules(
  rules: HighlightRule[],
  dark = true,
): CompiledRule[] {
  const compiled: CompiledRule[] = []
  for (const rule of rules) {
    if (!rule.enabled || !rule.pattern) continue
    let regex: RegExp
    try {
      regex = new RegExp(rule.pattern, 'gi')
    } catch {
      continue
    }
    const raw = hexToRgb(rule.color)
    if (!raw) continue
    const rgb = dark ? raw : readableOnLight(raw)
    compiled.push({
      regex,
      open: `\x1b[${rule.bold ? '1;' : ''}38;2;${rgb[0]};${rgb[1]};${rgb[2]}m`,
      close: rule.bold ? '\x1b[22m\x1b[39m' : FG_DEFAULT,
    })
  }
  return compiled
}

/** 浅色终端的背景色 */
const LIGHT_BG: [number, number, number] = [250, 250, 250]

/** WCAG 相对亮度 */
function relativeLuminance([r, g, b]: [number, number, number]): number {
  const channel = (value: number) => {
    const s = value / 255
    return s <= 0.03928 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4
  }
  return 0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b)
}

function contrastOnLight(rgb: [number, number, number]): number {
  const a = relativeLuminance(rgb)
  const b = relativeLuminance(LIGHT_BG)
  return (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05)
}

/**
 * 规则色是按深色背景挑的，直接画在浅色终端上会看不清。
 * 逐级往黑色混，直到达到 4.5:1 对比度，尽量保住色相。
 */
function readableOnLight(
  rgb: [number, number, number],
): [number, number, number] {
  for (let amount = 0.1; amount <= 0.8; amount += 0.1) {
    const mixed: [number, number, number] = [
      Math.round(rgb[0] * (1 - amount)),
      Math.round(rgb[1] * (1 - amount)),
      Math.round(rgb[2] * (1 - amount)),
    ]
    if (contrastOnLight(mixed) >= 4.5) return mixed
  }
  return [
    Math.round(rgb[0] * 0.2),
    Math.round(rgb[1] * 0.2),
    Math.round(rgb[2] * 0.2),
  ]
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
 * 行尾文本最多压 TAIL_IDLE 时间（由 TerminalView 空闲刷新）；行尾是空白、
 * 或者只有 \r 的进度条，都会立刻吐出，提示符不会延迟显示。
 * 行尾换行会一直扣到下一批内容到齐再写，光标不会先闪到下一行行首。
 */
const MAX_TAIL = 4096

/** 最后一个可见字符是空格或制表符（行尾可能还跟着完整的 SGR 复位序列） */
function endsWithBlank(text: string): boolean {
  if (!text) return false
  const last = text.charCodeAt(text.length - 1)
  // 绝大多数情况不用解析转义序列
  if (last === 0x20 || last === 0x09) return true
  const plain = stripAnsi(text)
  return plain.endsWith(' ') || plain.endsWith('\t')
}

export class LogEnhancer {
  /** 当前行尚未输出的部分：等换行或空闲刷新时再染色输出 */
  private tail = ''
  /** 结尾处不完整的转义序列，等下一块补齐 */
  private pendingEscape = ''
  /**
   * 已经到齐、但还没写出去的行尾换行。设备常把回车回显和随后的输出/提示符
   * 分成两次发，如果先把 \r\n 写出去，光标会在下一行行首单独渲染一帧（闪一下）。
   * 扣到下一批内容（或显式刷新）时一起写，光标就直接落在新内容后面。
   */
  private pendingEol = ''

  reset() {
    this.tail = ''
    this.pendingEscape = ''
    this.pendingEol = ''
  }

  hasTail(): boolean {
    return this.tail.length > 0 || this.pendingEol.length > 0
  }

  /** 是否有未输出的行尾文本（空闲刷新只关心这个；挂起的换行要继续等下一批） */
  hasText(): boolean {
    return this.tail.length > 0
  }

  /** 取出并染色当前行尾（提示符、空闲刷新、切换模式前调用） */
  takeTail(rules: CompiledRule[]): string {
    const eol = this.pendingEol
    this.pendingEol = ''
    if (!this.tail) return eol
    const text = this.tail
    this.tail = ''
    return eol + renderLine(text, rules)
  }

  push(text: string, rules: CompiledRule[]): string {
    if (!text && !this.pendingEol) return ''
    // 顺序必须是：挂起的换行 → 行尾文本 → 未完成的转义序列 → 新数据
    // （转义序列是在行尾之后才出现的，拼反会把 SGR 参数漏成可见字符）
    let buffer = this.pendingEol + this.tail + this.pendingEscape + text
    this.pendingEol = ''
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

    // 进度条用 \r 覆盖同一行：只有 \r 正好停在这批数据的末尾时才切段输出。
    // 夹在中间的 \r 是「回到行首重画」（readline 补全后会这样重写提示符），
    // 必须和后面的文字一起写，否则光标会先单独落到行首闪一下。
    if (buffer.length > 1 && buffer.endsWith('\r')) {
      out += renderLine(buffer, rules)
      buffer = ''
    }

    // 行尾是空白就立刻输出：空白不可能是一个待续的高亮 token 的一部分，
    // 而 shell 提示符（`root@host:~$ `）几乎都以空格结尾。如果提示符和前面的
    // `\r\n` 分成两次写，终端会先在下一行行首渲染一帧光标，再跳到提示符末尾。
    // 彩色提示符的空格后面常跟一个 SGR 复位序列，只看可见字符。
    if (endsWithBlank(buffer)) {
      out += renderLine(buffer, rules)
      buffer = ''
    }

    // 超长且没有换行的行不要无限缓存
    if (buffer.length > MAX_TAIL) {
      const keep = 256
      out += renderLine(buffer.slice(0, buffer.length - keep), rules)
      buffer = buffer.slice(buffer.length - keep)
    }

    this.tail = buffer
    // 行尾换行先扣住，等下一批内容到了再一起写：只写 \r\n 的话，终端会先
    // 把光标画到下一行行首；命令输出/提示符晚到几毫秒，看起来就是闪一下。
    if (out.endsWith('\r\n')) {
      this.pendingEol = '\r\n'
      out = out.slice(0, -2)
    } else if (out.endsWith('\n')) {
      this.pendingEol = '\n'
      out = out.slice(0, -1)
    }
    return out
  }
}
