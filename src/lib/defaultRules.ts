import type { HighlightRule } from './types'

/**
 * 默认高亮规则（WindTerm / Monokai 配色）。
 * 数组顺序即优先级：先匹配到的区间优先，
 * 所以日期、时间戳、IP / MAC / 十六进制 要排在"纯数字"之前。
 */
export function defaultRules(): HighlightRule[] {
  return [
    {
      id: 'lv-fatal',
      name: '致命 / 崩溃',
      pattern: '\\b(FATAL|CRITICAL|PANIC|kernel panic|OOM|segfault)\\b',
      color: '#f92672',
      bold: true,
      enabled: true,
    },
    {
      id: 'lv-error',
      name: 'ERROR / 错误',
      pattern: '\\b(ERROR|ERR|FAILED|FAIL|错误|失败|异常)\\b',
      color: '#f92672',
      bold: true,
      enabled: true,
    },
    {
      id: 'lv-warn',
      name: 'WARN / 警告',
      pattern: '\\b(WARN|WARNING|警告|超时|timeout|timed out)\\b',
      color: '#e6db74',
      bold: true,
      enabled: true,
    },
    {
      id: 'lv-info',
      name: 'INFO / 信息',
      pattern: '\\b(INFO|NOTICE|信息)\\b',
      color: '#5c9cd6',
      enabled: true,
    },
    {
      id: 'lv-debug',
      name: 'DEBUG / TRACE',
      pattern: '\\b(DEBUG|TRACE|VERBOSE)\\b',
      color: '#d59045',
      enabled: true,
    },
    {
      id: 'ok',
      name: 'OK / 成功',
      pattern: '\\b(OK|SUCCESS|DONE|PASS|成功|完成)\\b',
      color: '#a6e22e',
      enabled: true,
    },
    {
      id: 'date',
      name: '日期 MM/DD',
      pattern: '\\b\\d{1,2}/\\d{1,2}\\b',
      color: '#ae81ff',
      enabled: true,
    },
    {
      id: 'time',
      name: '时间戳',
      pattern: '\\b\\d{1,2}:\\d{2}:\\d{2}\\b',
      color: '#a6e22e',
      enabled: true,
    },
    {
      id: 'tag',
      name: '日志标签 [TAG]',
      pattern: '\\[[A-Z][A-Z0-9_]{2,}\\]',
      color: '#e6db74',
      enabled: true,
    },
    {
      id: 'ip',
      name: 'IP 地址',
      pattern: '\\b(?:\\d{1,3}\\.){3}\\d{1,3}\\b',
      color: '#66d9ef',
      enabled: true,
    },
    {
      id: 'mac',
      name: 'MAC 地址',
      pattern: '\\b(?:[0-9A-Fa-f]{2}[:-]){5}[0-9A-Fa-f]{2}\\b',
      color: '#fd971f',
      enabled: true,
    },
    {
      id: 'hex',
      name: '十六进制',
      pattern: '\\b0[xX][0-9a-fA-F]+\\b',
      color: '#ae81ff',
      enabled: true,
    },
    {
      id: 'num',
      name: '数字',
      pattern: '(?<![\\w.])-?\\d+(?:\\.\\d+)?(?:[eE][+-]?\\d+)?',
      color: '#ae81ff',
      enabled: true,
    },
  ]
}

/** 上一版默认规则（暗色 theme），用于判断用户是否动过规则 */
const LEGACY: Record<string, { pattern: string; color: string; bold: boolean }> =
  {
    'lv-fatal': {
      pattern: '\\b(FATAL|CRITICAL|PANIC|kernel panic|OOM|segfault)\\b',
      color: '#fca5a5',
      bold: true,
    },
    'lv-error': {
      pattern: '\\b(ERROR|ERR|FAILED|FAIL|错误|失败|异常)\\b',
      color: '#f87171',
      bold: true,
    },
    'lv-warn': {
      pattern: '\\b(WARN|WARNING|警告|超时|timeout|timed out)\\b',
      color: '#fbbf24',
      bold: true,
    },
    'lv-info': {
      pattern: '\\b(INFO|NOTICE|信息)\\b',
      color: '#38bdf8',
      bold: false,
    },
    'lv-debug': {
      pattern: '\\b(DEBUG|TRACE|VERBOSE)\\b',
      color: '#71717a',
      bold: false,
    },
    ok: {
      pattern: '\\b(OK|SUCCESS|DONE|PASS|成功|完成)\\b',
      color: '#34d399',
      bold: false,
    },
    ip: {
      pattern: '\\b(?:\\d{1,3}\\.){3}\\d{1,3}\\b',
      color: '#4ade80',
      bold: false,
    },
    mac: {
      pattern: '\\b(?:[0-9A-Fa-f]{2}[:-]){5}[0-9A-Fa-f]{2}\\b',
      color: '#a3e635',
      bold: false,
    },
    time: {
      pattern: '\\b\\d{1,2}:\\d{2}:\\d{2}(?:\\.\\d{1,6})?\\b',
      color: '#52525b',
      bold: false,
    },
    hex: {
      pattern: '\\b0[xX][0-9a-fA-F]+\\b',
      color: '#c084fc',
      bold: false,
    },
    num: {
      pattern: '(?<![\\w.])-?\\d+(?:\\.\\d+)?(?:[eE][+-]?\\d+)?',
      color: '#2dd4bf',
      bold: false,
    },
  }

/** WindTerm 配色第一版（数字绿色、时间含毫秒），同样允许自动升级 */
const LEGACY_WINDTERM: Record<
  string,
  { pattern: string; color: string; bold: boolean }
> = {
  'lv-fatal': {
    pattern: '\\b(FATAL|CRITICAL|PANIC|kernel panic|OOM|segfault)\\b',
    color: '#f92672',
    bold: true,
  },
  'lv-error': {
    pattern: '\\b(ERROR|ERR|FAILED|FAIL|错误|失败|异常)\\b',
    color: '#f92672',
    bold: true,
  },
  'lv-warn': {
    pattern: '\\b(WARN|WARNING|警告|超时|timeout|timed out)\\b',
    color: '#e6db74',
    bold: true,
  },
  'lv-info': {
    pattern: '\\b(INFO|NOTICE|信息)\\b',
    color: '#5c9cd6',
    bold: false,
  },
  'lv-debug': {
    pattern: '\\b(DEBUG|TRACE|VERBOSE)\\b',
    color: '#d59045',
    bold: false,
  },
  ok: {
    pattern: '\\b(OK|SUCCESS|DONE|PASS|成功|完成)\\b',
    color: '#a6e22e',
    bold: false,
  },
  date: {
    pattern: '\\b\\d{1,2}/\\d{1,2}\\b',
    color: '#ae81ff',
    bold: false,
  },
  time: {
    pattern: '\\b\\d{1,2}:\\d{2}:\\d{2}(?:[.:]\\d{1,6})?\\b',
    color: '#a6e22e',
    bold: false,
  },
  tag: {
    pattern: '\\[[A-Z][A-Z0-9_]{2,}\\]',
    color: '#e6db74',
    bold: false,
  },
  ip: {
    pattern: '\\b(?:\\d{1,3}\\.){3}\\d{1,3}\\b',
    color: '#66d9ef',
    bold: false,
  },
  mac: {
    pattern: '\\b(?:[0-9A-Fa-f]{2}[:-]){5}[0-9A-Fa-f]{2}\\b',
    color: '#fd971f',
    bold: false,
  },
  hex: {
    pattern: '\\b0[xX][0-9a-fA-F]+\\b',
    color: '#ae81ff',
    bold: false,
  },
  num: {
    pattern: '(?<![\\w.])-?\\d+(?:\\.\\d+)?(?:[eE][+-]?\\d+)?',
    color: '#a6e22e',
    bold: false,
  },
}

function matchesDefaults(
  rules: HighlightRule[],
  signatures: Record<string, { pattern: string; color: string; bold: boolean }>,
): boolean {
  const ids = Object.keys(signatures)
  if (rules.length !== ids.length) return false
  return rules.every((rule) => {
    const sig = signatures[rule.id]
    return (
      !!sig &&
      sig.pattern === rule.pattern &&
      sig.color.toLowerCase() === rule.color.toLowerCase() &&
      Boolean(rule.bold) === sig.bold
    )
  })
}

/**
 * 规则迁移：整组规则仍是历史默认（pattern/颜色/加粗都没动）时，
 * 升级为当前配色；用户自己改过或加过规则就原样保留。
 */
export function migrateRules(
  rules: HighlightRule[] | null | undefined,
): HighlightRule[] {
  if (!rules || rules.length === 0) return defaultRules()
  if (matchesDefaults(rules, LEGACY) || matchesDefaults(rules, LEGACY_WINDTERM)) {
    return defaultRules()
  }
  return rules
}
