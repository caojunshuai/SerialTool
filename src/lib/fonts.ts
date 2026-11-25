/** 终端默认字体栈：Cascadia / JetBrains / Consolas，中文回退雅黑 */
export const DEFAULT_FONT_FAMILY =
  '"Cascadia Mono", "JetBrains Mono", Consolas, "Microsoft YaHei", monospace'

/** 自定义字体在设置下拉里的哨兵值 */
export const CUSTOM_FONT = '__custom__'

export interface FontFamilyInfo {
  name: string
  /** 含等宽字形（列表里排前面） */
  monospaced: boolean
}

/** 读取系统字体失败时的兜底列表 */
export const FALLBACK_FONT_FAMILIES: FontFamilyInfo[] = [
  { name: 'Cascadia Code', monospaced: true },
  { name: 'Cascadia Mono', monospaced: true },
  { name: 'Consolas', monospaced: true },
  { name: 'Courier New', monospaced: true },
  { name: 'Fira Code', monospaced: true },
  { name: 'JetBrains Mono', monospaced: true },
  { name: 'Source Code Pro', monospaced: true },
  { name: '更纱黑体 Mono', monospaced: true },
]

/** 字体族名 → 完整 CSS 字体栈（中文回退雅黑，最后 monospace） */
export function fontStackFor(name: string): string {
  const family = name.replace(/"/g, '').trim()
  return `"${family}", Consolas, "Microsoft YaHei", monospace`
}
