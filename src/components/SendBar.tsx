import { useRef, useState, type KeyboardEvent } from 'react'
import { Send } from 'lucide-react'

import { useStore } from '../lib/store'
import type { AppendMode, MacroFormat } from '../lib/types'
import { Button, Input, Select } from './ui'

export function SendBar() {
  const connection = useStore((s) => s.connection)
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
    const ok = await send(value, format, append)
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
    <div className="flex shrink-0 items-center gap-2 border-t border-white/10 bg-[#0a0e17] px-3 py-2">
      <Input
        ref={inputRef}
        value={text}
        onChange={(event) => setText(event.target.value)}
        onKeyDown={onKeyDown}
        spellCheck={false}
        placeholder={
          connection
            ? '输入要发送的数据，Enter 发送，↑↓ 翻历史'
            : '未连接 — 先打开串口'
        }
        className="min-w-0 flex-1 font-mono"
      />
      <Select
        value={format}
        onChange={(event) => setFormat(event.target.value as MacroFormat)}
        className="w-[78px] shrink-0"
        title="发送格式"
      >
        <option value="text">文本</option>
        <option value="hex">HEX</option>
      </Select>
      <Select
        value={append}
        onChange={(event) => setAppend(event.target.value as AppendMode)}
        disabled={format === 'hex'}
        className="w-[96px] shrink-0"
        title="结尾字符"
      >
        <option value="none">无结尾</option>
        <option value="crlf">CRLF</option>
        <option value="cr">CR</option>
        <option value="lf">LF</option>
      </Select>
      <Button
        variant="primary"
        onClick={() => void run()}
        disabled={!connection || !text}
        className="px-4"
      >
        <Send size={13} />
        发送
      </Button>
    </div>
  )
}
