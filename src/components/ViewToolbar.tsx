import { useEffect, useRef } from 'react'
import {
  ChevronDown,
  ChevronUp,
  Eraser,
  Highlighter,
  Keyboard,
  Lock,
  Search,
  Terminal,
  X,
} from 'lucide-react'

import type { SearchResult } from './TerminalView'
import { cx, IconButton } from './ui'

interface ViewToolbarProps {
  searchOpen: boolean
  query: string
  caseSensitive: boolean
  result: SearchResult
  enhance: boolean
  interactive: boolean
  localEcho: boolean
  onOpenSearch: () => void
  onCloseSearch: () => void
  onQueryChange: (value: string) => void
  onToggleCase: () => void
  onPrev: () => void
  onNext: () => void
  onToggleEnhance: () => void
  onToggleInteractive: () => void
  onToggleLocalEcho: () => void
  onClear: () => void
}

export function ViewToolbar(props: ViewToolbarProps) {
  const inputRef = useRef<HTMLInputElement>(null)

  useEffect(() => {
    if (props.searchOpen) inputRef.current?.focus()
  }, [props.searchOpen])

  const position =
    props.result.index >= 0 ? props.result.index + 1 : props.result.count > 0 ? '—' : '0'

  return (
    <div className="flex h-9 shrink-0 items-center gap-2 border-b border-white/10 bg-[#0a0e17] px-3">
      <button
        type="button"
        onClick={props.onToggleInteractive}
        title={
          props.interactive
            ? '已识别为终端，键盘输入会发送到设备；点击可切回只读'
            : '未检测到终端提示符：输入不会发送。点击启用键盘输入'
        }
        className={cx(
          'flex h-7 shrink-0 items-center gap-1.5 rounded-md border px-2 text-[11px] transition-colors',
          props.interactive
            ? 'border-emerald-500/25 bg-emerald-500/10 text-emerald-300'
            : 'border-amber-500/25 bg-amber-500/10 text-amber-300 hover:bg-amber-500/15',
        )}
      >
        {props.interactive ? <Terminal size={13} /> : <Lock size={12} />}
        {props.interactive ? '可交互' : '只读'}
      </button>

      <span className="text-[11px] text-zinc-700">|</span>

      {props.searchOpen ? (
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
            placeholder="搜索终端内容…"
            className="w-56 bg-transparent font-mono text-xs text-zinc-100 outline-none placeholder:text-zinc-600"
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
          <span className="min-w-[56px] text-center font-mono text-[11px] text-zinc-500">
            {props.query ? `${position}/${props.result.count}` : '—'}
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
      )}

      <div className="flex-1" />

      <button
        type="button"
        onClick={props.onToggleEnhance}
        title="行首时间戳 + 规则高亮；全屏程序运行时会自动暂停"
        className={cx(
          'flex h-7 items-center gap-1.5 rounded-md px-2 text-[11px] transition-colors',
          props.enhance
            ? 'bg-emerald-500/10 text-emerald-300'
            : 'text-zinc-500 hover:bg-white/[0.06] hover:text-zinc-200',
        )}
      >
        <Highlighter size={13} />
        时间戳 / 高亮
      </button>

      <button
        type="button"
        onClick={props.onToggleLocalEcho}
        title="设备不回显时打开（运行 vi 等全屏程序请关闭）"
        className={cx(
          'flex h-7 items-center gap-1.5 rounded-md px-2 text-[11px] transition-colors',
          props.localEcho
            ? 'bg-sky-500/10 text-sky-300'
            : 'text-zinc-500 hover:bg-white/[0.06] hover:text-zinc-200',
        )}
      >
        <Keyboard size={13} />
        本地回显
      </button>

      <IconButton onClick={props.onClear} title="清空终端" className="h-7 w-7">
        <Eraser size={14} />
      </IconButton>
    </div>
  )
}
