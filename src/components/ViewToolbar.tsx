import { useEffect, useRef } from 'react'
import {
  ChevronDown,
  ChevronUp,
  CircleDot,
  Clock,
  Eraser,
  Highlighter,
  Keyboard,
  Lock,
  Plug,
  Search,
  Square,
  Unplug,
  X,
} from 'lucide-react'

import type { SearchResult } from './TerminalView'
import { cx, IconButton } from './ui'

interface ViewToolbarProps {
  searchOpen: boolean
  /** 自增触发重新聚焦：Ctrl+F 时搜索框可能已打开但失焦 */
  searchFocus: number
  query: string
  caseSensitive: boolean
  result: SearchResult
  timestamps: boolean
  enhance: boolean
  connected: boolean
  recording: boolean
  readOnly: boolean
  localEcho: boolean
  onOpenSearch: () => void
  onCloseSearch: () => void
  onQueryChange: (value: string) => void
  onToggleCase: () => void
  onPrev: () => void
  onNext: () => void
  onToggleRecording: () => void
  onToggleTimestamps: () => void
  onToggleEnhance: () => void
  onToggleConnection: () => void
  onToggleLocalEcho: () => void
  onClear: () => void
}

export function ViewToolbar(props: ViewToolbarProps) {
  const inputRef = useRef<HTMLInputElement>(null)

  useEffect(() => {
    if (!props.searchOpen) return
    const input = inputRef.current
    if (!input) return
    input.focus()
    // 再次 Ctrl+F 时全选，直接输入即可替换旧关键字
    input.select()
  }, [props.searchOpen, props.searchFocus])

  const position =
    props.result.index >= 0 ? props.result.index + 1 : props.result.count > 0 ? '—' : '0'

  return (
    <div className="flex h-9 shrink-0 items-center gap-2 border-b border-white/10 bg-[#21252b] px-3">
      <button
        type="button"
        onClick={props.onToggleConnection}
        title={
          props.connected
            ? '关闭串口，保留标签和历史；可再次连接'
            : '用会话保存的配置重新打开串口'
        }
        className={cx(
          'flex h-7 shrink-0 items-center gap-1.5 rounded-md border px-2.5 text-[11px] transition-colors',
          props.connected
            ? 'border-red-500/25 bg-red-500/10 text-red-300 hover:bg-red-500/20'
            : 'border-emerald-500/30 bg-emerald-500/15 text-emerald-300 hover:bg-emerald-500/20',
        )}
      >
        {props.connected ? <Unplug size={13} /> : <Plug size={13} />}
        {props.connected ? '断开' : '连接'}
      </button>

      {props.connected && props.readOnly && (
        <span
          title="连接配置里关闭了交互式终端，键盘输入不会发给设备"
          className="flex h-7 shrink-0 items-center gap-1 rounded-md border border-amber-500/20 bg-amber-500/10 px-1.5 text-[10px] text-amber-300"
        >
          <Lock size={10} />
          只读
        </span>
      )}

      <button
        type="button"
        onClick={props.onToggleRecording}
        disabled={!props.connected}
        title={
          props.recording
            ? '停止录制，日志文件按端口分目录、以开始时间命名'
            : '开始录制：写入当前会话日志（内容在设置里选文本/原始字节）'
        }
        className={cx(
          'flex h-7 shrink-0 items-center gap-1.5 rounded-md border px-2.5 text-[11px] transition-colors disabled:cursor-not-allowed disabled:opacity-40',
          props.recording
            ? 'border-red-500/30 bg-red-500/10 text-red-300 hover:bg-red-500/20'
            : 'border-white/10 bg-white/[0.04] text-zinc-300 hover:bg-white/[0.08]',
        )}
      >
        {props.recording ? <Square size={11} /> : <CircleDot size={13} />}
        {props.recording ? '停止录制' : '录制'}
      </button>

      <span className="text-[11px] text-zinc-600">|</span>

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
            className="w-56 bg-transparent font-mono text-xs text-zinc-100 outline-none placeholder:text-zinc-500"
          />
          <button
            type="button"
            onClick={props.onToggleCase}
            title="区分大小写"
            className={cx(
              'rounded px-1 text-[11px] font-semibold transition-colors',
              props.caseSensitive
                ? 'text-emerald-400'
                : 'text-zinc-500 hover:text-zinc-300',
            )}
          >
            Aa
          </button>
          <span className="min-w-[56px] text-center font-mono text-[11px] text-zinc-400">
            {props.query ? `${position}/${props.result.count}` : '—'}
          </span>
          <button
            type="button"
            onClick={props.onPrev}
            title="上一个 (Shift+Enter)"
            className="text-zinc-400 hover:text-zinc-100"
          >
            <ChevronUp size={14} />
          </button>
          <button
            type="button"
            onClick={props.onNext}
            title="下一个 (Enter)"
            className="text-zinc-400 hover:text-zinc-100"
          >
            <ChevronDown size={14} />
          </button>
          <button
            type="button"
            onClick={props.onCloseSearch}
            title="关闭搜索 (Esc)"
            className="text-zinc-400 hover:text-zinc-100"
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
          <Keyboard size={12} className="text-zinc-500" />
          <span className="font-mono text-[10px] text-zinc-500">Ctrl+F</span>
        </button>
      )}

      <div className="flex-1" />

      <button
        type="button"
        onClick={props.onToggleTimestamps}
        title="每行左侧独立显示接收时间，不受设备输出影响；全屏程序运行时自动隐藏"
        className={cx(
          'flex h-7 items-center gap-1.5 rounded-md px-2 text-[11px] transition-colors',
          props.timestamps
            ? 'bg-emerald-500/10 text-emerald-300'
            : 'text-zinc-500 hover:bg-white/[0.06] hover:text-zinc-200',
        )}
      >
        <Clock size={13} />
        时间戳
      </button>

      <button
        type="button"
        onClick={props.onToggleEnhance}
        title="按高亮规则给日志文本着色；全屏程序运行时自动暂停"
        className={cx(
          'flex h-7 items-center gap-1.5 rounded-md px-2 text-[11px] transition-colors',
          props.enhance
            ? 'bg-emerald-500/10 text-emerald-300'
            : 'text-zinc-500 hover:bg-white/[0.06] hover:text-zinc-200',
        )}
      >
        <Highlighter size={13} />
        高亮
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
