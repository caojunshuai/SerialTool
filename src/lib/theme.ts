import { getCurrentWindow } from '@tauri-apps/api/window'
import type { ThemeMode } from './types'
import { isTauri } from './ipc'

const THEME_KEY = 'serialtool:theme'

function isTheme(value: string | null): value is ThemeMode {
  return value === 'dark' || value === 'light' || value === 'mixed'
}

/** 原生窗口标题栏跟随主题：只有纯深色主题用深色标题栏 */
function syncWindowTheme(theme: ThemeMode): void {
  if (!isTauri()) return
  const native = theme === 'dark' ? 'dark' : 'light'
  void getCurrentWindow()
    .setTheme(native)
    .catch(() => {
      /* 标题栏主题设置失败不影响界面 */
    })
}

/** 把主题写到 <html data-theme>，具体配色见 index.css */
export function applyTheme(theme: ThemeMode): void {
  document.documentElement.dataset.theme = theme
  syncWindowTheme(theme)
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
    if (isTheme(saved)) {
      document.documentElement.dataset.theme = saved
      syncWindowTheme(saved)
    }
  } catch {
    /* noop */
  }
}
