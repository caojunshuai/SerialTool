import { readText as tauriReadText } from '@tauri-apps/plugin-clipboard-manager'

import { isTauri } from './ipc'

/** 复制到剪贴板：优先 Clipboard API，Tauri WebView 下回退 execCommand */
export async function copyText(text: string): Promise<boolean> {
  try {
    if (navigator.clipboard && window.isSecureContext) {
      await navigator.clipboard.writeText(text)
      return true
    }
  } catch {
    /* fallthrough */
  }
  try {
    const area = document.createElement('textarea')
    area.value = text
    area.setAttribute('readonly', '')
    area.style.position = 'fixed'
    area.style.top = '-1000px'
    area.style.opacity = '0'
    document.body.appendChild(area)
    area.select()
    area.setSelectionRange(0, area.value.length)
    const ok = document.execCommand('copy')
    area.remove()
    return ok
  } catch {
    return false
  }
}

/**
 * 读取剪贴板纯文本。WebView2 里 navigator.clipboard.readText 需要
 * 额外的剪贴板权限，Tauri 下走 clipboard-manager 插件更可靠。
 * 读取失败返回 null，由调用方决定提示。
 */
export async function readClipboardText(): Promise<string | null> {
  try {
    if (isTauri()) return await tauriReadText()
  } catch {
    /* fallthrough */
  }
  try {
    if (navigator.clipboard?.readText && window.isSecureContext) {
      return await navigator.clipboard.readText()
    }
  } catch {
    /* 浏览器里需要用户授权或安全上下文 */
  }
  return null
}
