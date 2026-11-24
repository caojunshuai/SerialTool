import { forwardRef, useEffect, useImperativeHandle, useRef } from 'react'
import { Terminal } from '@xterm/xterm'
import { FitAddon } from '@xterm/addon-fit'

export interface TerminalHandle {
  write: (text: string) => void
  clear: () => void
  focus: () => void
  fit: () => void
  scrollToBottom: () => void
}

interface TerminalViewProps {
  fontSize: number
  localEcho: boolean
  onInput: (data: string) => void
}

export const TerminalView = forwardRef<TerminalHandle, TerminalViewProps>(
  function TerminalView(props, ref) {
    const hostRef = useRef<HTMLDivElement>(null)
    const termRef = useRef<Terminal | null>(null)
    const fitRef = useRef<FitAddon | null>(null)
    const onInputRef = useRef(props.onInput)
    const localEchoRef = useRef(props.localEcho)

    useEffect(() => {
      onInputRef.current = props.onInput
    }, [props.onInput])

    useEffect(() => {
      localEchoRef.current = props.localEcho
    }, [props.localEcho])

    useEffect(() => {
      const host = hostRef.current
      if (!host) return
      const term = new Terminal({
        fontFamily:
          '"Cascadia Mono", "JetBrains Mono", Consolas, "Microsoft YaHei", monospace',
        fontSize: props.fontSize,
        lineHeight: 1.25,
        cursorBlink: true,
        scrollback: 20_000,
        convertEol: false,
        theme: {
          background: '#080c14',
          foreground: '#d4d4d8',
          cursor: '#38bdf8',
          cursorAccent: '#080c14',
          selectionBackground: 'rgba(56, 189, 248, 0.3)',
          black: '#18181b',
          red: '#f87171',
          green: '#4ade80',
          yellow: '#fbbf24',
          blue: '#60a5fa',
          magenta: '#c084fc',
          cyan: '#22d3ee',
          white: '#e4e4e7',
          brightBlack: '#52525b',
          brightRed: '#fca5a5',
          brightGreen: '#86efac',
          brightYellow: '#fde68a',
          brightBlue: '#93c5fd',
          brightMagenta: '#d8b4fe',
          brightCyan: '#67e8f9',
          brightWhite: '#fafafa',
        },
      })
      const fit = new FitAddon()
      term.loadAddon(fit)
      term.open(host)
      termRef.current = term
      fitRef.current = fit

      const safeFit = () => {
        if (host.clientWidth === 0 || host.clientHeight === 0) return
        try {
          fit.fit()
        } catch {
          /* 容器尚未布局完成 */
        }
      }
      const raf = requestAnimationFrame(safeFit)
      const observer = new ResizeObserver(safeFit)
      observer.observe(host)

      const sub = term.onData((data) => {
        if (localEchoRef.current) term.write(data)
        onInputRef.current(data)
      })

      term.focus()

      return () => {
        cancelAnimationFrame(raf)
        sub.dispose()
        observer.disconnect()
        term.dispose()
        termRef.current = null
        fitRef.current = null
      }
    }, [])

    useEffect(() => {
      const term = termRef.current
      if (!term) return
      term.options.fontSize = props.fontSize
      const host = hostRef.current
      if (host && host.clientWidth > 0) {
        try {
          fitRef.current?.fit()
        } catch {
          /* noop */
        }
      }
    }, [props.fontSize])

    useImperativeHandle(
      ref,
      () => ({
        write(text: string) {
          const term = termRef.current
          if (!term) return
          const buffer = term.buffer.active
          const atBottom = buffer.viewportY >= buffer.baseY - 1
          // 用户没有往上翻时保持贴底；往上翻时不要抢滚动位置
          term.write(text, () => {
            if (atBottom) term.scrollToBottom()
          })
        },
        clear() {
          termRef.current?.clear()
        },
        focus() {
          termRef.current?.focus()
        },
        fit() {
          try {
            fitRef.current?.fit()
          } catch {
            /* noop */
          }
        },
        scrollToBottom() {
          termRef.current?.scrollToBottom()
        },
      }),
      [],
    )

    return (
      <div className="h-full w-full overflow-hidden bg-[#080c14] px-1 pt-1">
        <div ref={hostRef} className="h-full w-full" />
      </div>
    )
  },
)
