import type { ThemeMode } from './types'

const THEME_KEY = 'serialtool:theme'

function isTheme(value: string | null): value is ThemeMode {
  return value === 'dark' || value === 'light' || value === 'mixed'
}

/** 把主题写到 <html data-theme>，具体配色见 index.css */
export function applyTheme(theme: ThemeMode): void {
  document.documentElement.dataset.theme = theme
  try {
    localStorage.setItem(THEME_KEY, theme)
  } catch {
    /* 隐私模式等场景忽略 */
  }
}

/** 首屏渲染前恢复上次主题，避免浅色主题启动时闪一下深色 */
export function restoreTheme(): void {
  try {
    const saved = localStorage.getItem(THEME_KEY)
    if (isTheme(saved)) document.documentElement.dataset.theme = saved
  } catch {
    /* noop */
  }
}
