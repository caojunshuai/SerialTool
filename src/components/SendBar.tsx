import { useEffect, useRef, useState, type KeyboardEvent } from 'react'
import { Keyboard, Send, X } from 'lucide-react'

import { useStore } from '../lib/store'
import type { AppendMode, MacroFormat } from '../lib/types'
import { Button, cx, IconButton, Input, Select } from './ui'

export function SendBar({
  sessionId,
  enabled,
  focusSignal,
  onEscape,
}: {
  sessionId: number
  enabled: boolean
  /** 自增触发聚焦：快捷键从终端或别处切回发送框 */
  focusSignal: number
  /** Esc 退出输入：把焦点还给终端 */
  onEscape: () => void
}) {
  const send = useStore((s) => s.send)
  const focusShortcut = useStore((s) => s.settings.shortcutFocusSend)
  const [text, setText] = useState('')
  const [format, setFormat] = useState<MacroFormat>('text')
  const [append, setAppend] = useState<AppendMode>('crlf')
  const history = useRef<string[]>([])
  const [cursor, setCursor] = useState(-1)
  const inputRef = useRef<HTMLInputElement>(null)

  useEffect(() => {
    if (!focusSignal) return
    const input = inputRef.current
    if (!input) return
    input.focus()
    // 光标落到末尾，接着上次的内容继续写
    input.setSelectionRange(input.value.length, input.value.length)
  }, [focusSignal])

  const run = async () => {
    const value = text
    if (!value) return
    const ok = await send(sessionId, value, format, append)
    if (ok) {
      history.current = [
        value,
        ...history.current.filter((item) => item !== value),
      ].slice(0, 100)
      setCursor(-1)
      inputRef.current?.focus()
    }
  }

  const navigate = (delta: 1 | -1) => {
    if (history.current.length === 0) return
    const next = Math.max(
      -1,
      Math.min(history.current.length - 1, cursor + delta),
    )
    setCursor(next)
    setText(next < 0 ? '' : history.current[next])
  }

  const onKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.key === 'Escape' && !event.nativeEvent.isComposing) {
      event.preventDefault()
      event.currentTarget.blur()
      onEscape()
      return
    }
    if (event.key === 'Enter' && !event.nativeEvent.isComposing) {
      event.preventDefault()
      void run()
      return
    }
    if (event.key === 'ArrowUp') {
      event.preventDefault()
      navigate(1)
    } else if (event.key === 'ArrowDown') {
      event.preventDefault()
      navigate(-1)
    }
  }

  return (
    <div className="flex shrink-0 items-center gap-2 border-t border-line bg-panel px-3 py-2">
      <div className="relative min-w-0 flex-1">
        <Input
          ref={inputRef}
          value={text}
          onChange={(event) => setText(event.target.value)}
          onKeyDown={onKeyDown}
          spellCheck={false}
          placeholder={enabled ? '输入数据…' : '连接已关闭'}
          title={`${focusShortcut} 聚焦发送框`}
          className={cx(
            'w-full font-mono',
            text ? 'pr-8' : 'pr-24',
          )}
        />
        {text ? (
          <IconButton
            title="清除"
            onClick={() => {
              setText('')
              setCursor(-1)
              inputRef.current?.focus()
            }}
            className="absolute right-1 top-1/2 h-6 w-6 -translate-y-1/2"
          >
            <X size={12} />
          </IconButton>
        ) : (
          <span
            className="pointer-events-none absolute right-2.5 top-1/2 flex -translate-y-1/2 items-center gap-1 text-zinc-500"
            title={`${focusShortcut} 聚焦发送框`}
          >
            <Keyboard size={12} className="text-zinc-500" />
            <span className="font-mono text-[10px] text-zinc-500">
              {focusShortcut}
            </span>
          </span>
        )}
      </div>
      <Select
        value={format}
        onChange={(value) => setFormat(value as MacroFormat)}
        options={[
          { value: 'text', label: '文本' },
          { value: 'hex', label: 'HEX' },
        ]}
        className="w-[78px] shrink-0"
        title="发送格式"
      />
      <Select
        value={append}
        onChange={(value) => setAppend(value as AppendMode)}
        options={[
          { value: 'none', label: '无结尾' },
          { value: 'crlf', label: 'CRLF' },
          { value: 'cr', label: 'CR' },
          { value: 'lf', label: 'LF' },
        ]}
        disabled={format === 'hex'}
        className="w-[96px] shrink-0"
        title="结尾字符"
      />
      <Button
        variant="primary"
        onClick={() => void run()}
        disabled={!enabled || !text}
        className="px-4"
      >
        <Send size={13} />
        发送
      </Button>
    </div>
  )
}
