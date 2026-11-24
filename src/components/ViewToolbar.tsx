import { useEffect, useRef } from 'react'
import {
  ArrowDownToLine,
  ChevronDown,
  ChevronUp,
  Eraser,
  Highlighter,
  Keyboard,
  Search,
  X,
} from 'lucide-react'

import { cx, IconButton } from './ui'

interface ViewToolbarProps {
  view: 'log' | 'terminal'
  searchOpen: boolean
  query: string
  caseSensitive: boolean
  count: number
  index: number
  follow: boolean
  localEcho: boolean
  onOpenSearch: () => void
  onCloseSearch: () => void
  onQueryChange: (value: string) => void
  onToggleCase: () => void
  onPrev: () => void
  onNext: () => void
  onToggleFollow: () => void
  onToggleLocalEcho: () => void
  onClear: () => void
  onOpenRules: () => void
}

export function ViewToolbar(props: ViewToolbarProps) {
  const inputRef = useRef<HTMLInputElement>(null)

  useEffect(() => {
    if (props.searchOpen) inputRef.current?.focus()
  }, [props.searchOpen])

  return (
    <div className="flex h-9 shrink-0 items-center gap-2 border-b border-white/10 bg-[#0a0e17] px-3">
      <span className="text-[11px] font-medium text-zinc-400">
        {props.view === 'log' ? '日志视图' : '终端视图'}
      </span>
      <span className="text-[11px] text-zinc-700">|</span>

      {props.view === 'log' ? (
        props.searchOpen ? (
          <div className="flex h-7 items-center gap-1 rounded-md border border-white/10 bg-black/40 px-2">
            <Search size={13} className="text-zinc-500" />
            <input
              ref={inputRef}
              value={props.query}
              onChange={(event) => props.onQueryChange(event.target.value)}
              onKeyDown={(event) => {
                if (event.key === 'Enter') {
                  event.preventDefault()
                  if (event.shiftKey) props.onPrev()
                  else props.onNext()
                } else if (event.key === 'Escape') {
                  event.preventDefault()
                  props.onCloseSearch()
                }
              }}
              placeholder="搜索接收内容…"
              className="w-52 bg-transparent font-mono text-xs text-zinc-100 outline-none placeholder:text-zinc-600"
            />
            <button
              type="button"
              onClick={props.onToggleCase}
              title="区分大小写"
              className={cx(
                'rounded px-1 text-[11px] font-semibold transition-colors',
                props.caseSensitive
                  ? 'text-emerald-400'
                  : 'text-zinc-600 hover:text-zinc-300',
              )}
            >
              Aa
            </button>
            <span className="min-w-[52px] text-center font-mono text-[11px] text-zinc-500">
              {props.query ? `${props.index}/${props.count}` : '—'}
            </span>
            <button
              type="button"
              onClick={props.onPrev}
              title="上一个 (Shift+Enter)"
              className="text-zinc-500 hover:text-zinc-100"
            >
              <ChevronUp size={14} />
            </button>
            <button
              type="button"
              onClick={props.onNext}
              title="下一个 (Enter)"
              className="text-zinc-500 hover:text-zinc-100"
            >
              <ChevronDown size={14} />
            </button>
            <button
              type="button"
              onClick={props.onCloseSearch}
              title="关闭搜索 (Esc)"
              className="text-zinc-500 hover:text-zinc-100"
            >
              <X size={13} />
            </button>
          </div>
        ) : (
          <button
            type="button"
            onClick={props.onOpenSearch}
            className="flex h-7 items-center gap-1.5 rounded-md px-2 text-[11px] text-zinc-500 transition-colors hover:bg-white/[0.06] hover:text-zinc-200"
          >
            <Search size={13} />
            搜索
            <Keyboard size={12} className="text-zinc-700" />
            <span className="font-mono text-[10px] text-zinc-700">Ctrl+F</span>
          </button>
        )
      ) : (
        <span className="text-[11px] text-zinc-600">
          全屏 TUI 模式（vi / top / htop 可直接使用）
        </span>
      )}

      <div className="flex-1" />

      {props.view === 'log' && (
        <>
          <button
            type="button"
            onClick={props.onToggleFollow}
            className={cx(
              'flex h-7 items-center gap-1.5 rounded-md px-2 text-[11px] transition-colors',
              props.follow
                ? 'bg-emerald-500/10 text-emerald-300'
                : 'text-zinc-500 hover:bg-white/[0.06] hover:text-zinc-200',
            )}
            title="自动滚动到最新"
          >
            <ArrowDownToLine size={13} />
            {props.follow ? '跟随中' : '已暂停'}
          </button>
          <IconButton
            onClick={props.onOpenRules}
            title="高亮规则"
            className="h-7 w-7"
          >
            <Highlighter size={14} />
          </IconButton>
        </>
      )}

      {props.view === 'terminal' && (
        <button
          type="button"
          onClick={props.onToggleLocalEcho}
          className={cx(
            'flex h-7 items-center gap-1.5 rounded-md px-2 text-[11px] transition-colors',
            props.localEcho
              ? 'bg-sky-500/10 text-sky-300'
              : 'text-zinc-500 hover:bg-white/[0.06] hover:text-zinc-200',
          )}
          title="设备不回显时打开"
        >
          <Keyboard size={13} />
          本地回显
        </button>
      )}

      <IconButton onClick={props.onClear} title="清空视图" className="h-7 w-7">
        <Eraser size={14} />
      </IconButton>
    </div>
  )
}
