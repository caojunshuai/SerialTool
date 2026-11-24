import type { HighlightRule } from './types'

/**
 * 默认高亮规则。数组顺序即优先级：先匹配到的区间优先，
 * 所以 IP / MAC / 时间戳 要排在"纯数字"之前。
 */
export function defaultRules(): HighlightRule[] {
  return [
    {
      id: 'lv-fatal',
      name: '致命 / 崩溃',
      pattern: '\\b(FATAL|CRITICAL|PANIC|kernel panic|OOM|segfault)\\b',
      color: '#fca5a5',
      bold: true,
      enabled: true,
    },
    {
      id: 'lv-error',
      name: 'ERROR / 错误',
      pattern: '\\b(ERROR|ERR|FAILED|FAIL|错误|失败|异常)\\b',
      color: '#f87171',
      bold: true,
      enabled: true,
    },
    {
      id: 'lv-warn',
      name: 'WARN / 警告',
      pattern: '\\b(WARN|WARNING|警告|超时|timeout|timed out)\\b',
      color: '#fbbf24',
      bold: true,
      enabled: true,
    },
    {
      id: 'lv-info',
      name: 'INFO / 信息',
      pattern: '\\b(INFO|NOTICE|信息)\\b',
      color: '#38bdf8',
      enabled: true,
    },
    {
      id: 'lv-debug',
      name: 'DEBUG / TRACE',
      pattern: '\\b(DEBUG|TRACE|VERBOSE)\\b',
      color: '#71717a',
      enabled: true,
    },
    {
      id: 'ok',
      name: 'OK / 成功',
      pattern: '\\b(OK|SUCCESS|DONE|PASS|成功|完成)\\b',
      color: '#34d399',
      enabled: true,
    },
    {
      id: 'ip',
      name: 'IP 地址',
      pattern: '\\b(?:\\d{1,3}\\.){3}\\d{1,3}\\b',
      color: '#4ade80',
      enabled: true,
    },
    {
      id: 'mac',
      name: 'MAC 地址',
      pattern: '\\b(?:[0-9A-Fa-f]{2}[:-]){5}[0-9A-Fa-f]{2}\\b',
      color: '#a3e635',
      enabled: true,
    },
    {
      id: 'time',
      name: '时间戳',
      pattern: '\\b\\d{1,2}:\\d{2}:\\d{2}(?:\\.\\d{1,6})?\\b',
      color: '#52525b',
      enabled: true,
    },
    {
      id: 'hex',
      name: '十六进制',
      pattern: '\\b0[xX][0-9a-fA-F]+\\b',
      color: '#c084fc',
      enabled: true,
    },
    {
      id: 'num',
      name: '数字',
      pattern: '(?<![\\w.])-?\\d+(?:\\.\\d+)?(?:[eE][+-]?\\d+)?',
      color: '#2dd4bf',
      enabled: true,
    },
  ]
}
