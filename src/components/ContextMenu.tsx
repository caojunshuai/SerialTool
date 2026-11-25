import { Fragment, useEffect, useLayoutEffect, useRef, useState } from 'react'
import { createPortal } from 'react-dom'
import type { ReactNode } from 'react'

import { cx } from './ui'

export interface ContextMenuItem {
  key: string
  label: string
  icon?: ReactNode
  disabled?: boolean
  /** 在这一项上方画一条分隔线 */
  divider?: boolean
  onSelect: () => void
}

export interface ContextMenuState {
  x: number
  y: number
  items: ContextMenuItem[]
}

const EDGE_GAP = 4

/**
 * 自绘右键菜单：原生 WebView 菜单是系统浅色样式，和界面割裂。
 * 固定在鼠标位置弹出，越界时向内收；点空白 / Esc / 窗口失焦都关闭。
 */
export function ContextMenu({
  state,
  onClose,
}: {
  state: ContextMenuState | null
  onClose: () => void
}) {
  const menuRef = useRef<HTMLDivElement>(null)
  const [pos, setPos] = useState<{ left: number; top: number } | null>(null)

  useEffect(() => {
    if (!state) {
      setPos(null)
      return
    }
    const onPointerDown = (event: MouseEvent) => {
      if (menuRef.current?.contains(event.target as Node)) return
      onClose()
    }
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== 'Escape') return
      event.preventDefault()
      event.stopPropagation()
      onClose()
    }
    const close = () => onClose()
    window.addEventListener('mousedown', onPointerDown, true)
    window.addEventListener('keydown', onKeyDown, true)
    window.addEventListener('blur', close)
    window.addEventListener('resize', close)
    return () => {
      window.removeEventListener('mousedown', onPointerDown, true)
      window.removeEventListener('keydown', onKeyDown, true)
      window.removeEventListener('blur', close)
      window.removeEventListener('resize', close)
    }
  }, [state, onClose])

  // 先按鼠标位置渲染，量到实际尺寸后向视口内收，避免菜单被裁掉
  useLayoutEffect(() => {
    if (!state) return
    const el = menuRef.current
    if (!el) return
    const rect = el.getBoundingClientRect()
    setPos({
      left: Math.max(
        EDGE_GAP,
        Math.min(state.x, window.innerWidth - rect.width - EDGE_GAP),
      ),
      top: Math.max(
        EDGE_GAP,
        Math.min(state.y, window.innerHeight - rect.height - EDGE_GAP),
      ),
    })
  }, [state])

  if (!state) return null

  return createPortal(
    <div
      ref={menuRef}
      role="menu"
      data-context-menu
      onContextMenu={(event) => event.preventDefault()}
      style={{
        position: 'fixed',
        left: pos?.left ?? state.x,
        top: pos?.top ?? state.y,
        minWidth: 150,
        visibility: pos ? 'visible' : 'hidden',
        zIndex: 100,
      }}
      className="rounded-md border border-line bg-elevated p-1 shadow-2xl shadow-black/70"
    >
      {state.items.map((item) => (
        <Fragment key={item.key}>
          {item.divider && <div className="my-1 h-px bg-line" />}
          <button
            type="button"
            role="menuitem"
            disabled={item.disabled}
            onClick={() => {
              onClose()
              item.onSelect()
            }}
            className={cx(
              'flex w-full items-center gap-2 whitespace-nowrap rounded px-2 py-1.5 text-left text-xs transition-colors',
              item.disabled
                ? 'cursor-default text-zinc-600'
                : 'text-zinc-300 hover:bg-hover hover:text-zinc-100',
            )}
          >
            {item.icon && (
              <span
                className={cx(
                  'flex h-3.5 w-3.5 shrink-0 items-center justify-center',
                  item.disabled ? 'text-zinc-600' : 'text-zinc-500',
                )}
              >
                {item.icon}
              </span>
            )}
            <span className="truncate">{item.label}</span>
          </button>
        </Fragment>
      ))}
    </div>,
    document.body,
  )
}
