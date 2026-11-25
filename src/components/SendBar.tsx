import { useRef, useState, type KeyboardEvent } from 'react'
import { Send, X } from 'lucide-react'

import { useStore } from '../lib/store'
import type { AppendMode, MacroFormat } from '../lib/types'
import { Button, IconButton, Input, Select } from './ui'

export function SendBar({
  sessionId,
  enabled,
}: {
  sessionId: number
  enabled: boolean
}) {
  const send = useStore((s) => s.send)
  const [text, setText] = useState('')
  const [format, setFormat] = useState<MacroFormat>('text')
  const [append, setAppend] = useState<AppendMode>('crlf')
  const history = useRef<string[]>([])
  const [cursor, setCursor] = useState(-1)
  const inputRef = useRef<HTMLInputElement>(null)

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
    <div className="flex shrink-0 items-center gap-2 border-t border-white/10 bg-[#21252b] px-3 py-2">
      <div className="relative min-w-0 flex-1">
        <Input
          ref={inputRef}
          value={text}
          onChange={(event) => setText(event.target.value)}
          onKeyDown={onKeyDown}
          spellCheck={false}
          placeholder={enabled ? '输入要发送的数据' : '连接已关闭'}
          className="w-full pr-8 font-mono"
        />
        {text && (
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
