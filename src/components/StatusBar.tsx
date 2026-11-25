import { Copy, FolderOpen } from 'lucide-react'

import { copyText } from '../lib/clipboard'
import { formatBytes } from '../lib/format'
import { invoke, isTauri } from '../lib/ipc'
import { useStore } from '../lib/store'
import { cx } from './ui'

export function StatusBar() {
  const sessions = useStore((s) => s.sessions)
  const activeId = useStore((s) => s.activeSessionId)
  const statuses = useStore((s) => s.statuses)
  const lineCounts = useStore((s) => s.lineCounts)
  const settings = useStore((s) => s.settings)
  const notify = useStore((s) => s.notify)

  const session = sessions.find((item) => item.id === activeId) ?? null
  const connected = session?.connected ?? false
  const status = activeId !== null ? statuses[activeId] : undefined
  const rx = status?.rxBytes ?? 0
  const tx = status?.txBytes ?? 0
  const lineStat = activeId !== null ? lineCounts[activeId] : undefined
  const lines = lineStat?.lines ?? 0
  const rolled = lineStat?.rolled ?? false
  const dir = session?.sessionDir ?? status?.sessionDir ?? null
  const shortDir = dir ? dir.split(/[\\/]/).slice(-2).join('\\') : ''

  return (
    <div className="flex h-7 shrink-0 items-center gap-3 border-t border-line bg-panel px-3 font-mono text-[11px] text-zinc-500">
      <span
        className={cx(
          'flex items-center gap-1.5',
          connected ? 'text-emerald-400' : 'text-zinc-400',
        )}
      >
        <span
          className={cx(
            'h-1.5 w-1.5 rounded-full',
            connected
              ? 'bg-emerald-400 shadow-[0_0_6px_1px] shadow-emerald-400/60'
              : 'bg-zinc-600',
          )}
        />
        {session
          ? `${session.portName} @ ${session.baudRate}${connected ? '' : '（已断开）'}`
          : '未连接'}
      </span>
      <span className="text-zinc-600">|</span>
      <span>
        RX <span className="text-zinc-300">{formatBytes(rx)}</span>
      </span>
      <span>
        TX <span className="text-zinc-300">{formatBytes(tx)}</span>
      </span>
      {session && (
        <span title="已接收行数 / 回滚上限">
          行数{' '}
          <span className="text-zinc-300">
            {lines.toLocaleString('zh-CN')}
          </span>
          <span className="text-zinc-600"> / </span>
          <span className="text-zinc-400">
            {settings.maxLines.toLocaleString('zh-CN')}
          </span>
          {rolled && (
            <span className="ml-1.5 rounded bg-amber-500/15 px-1 text-amber-300">
              已回滚
            </span>
          )}
        </span>
      )}
      {session && sessions.length > 1 && (
        <>
          <span className="text-zinc-600">|</span>
          <span>
            会话 <span className="text-zinc-300">{sessions.length}</span>
          </span>
        </>
      )}
      {shortDir && (
        <>
          <span className="text-zinc-600">|</span>
          <span className="flex min-w-0 items-center gap-1">
            <span className="truncate text-zinc-500" title={dir ?? ''}>
              会话日志 {shortDir}
            </span>
            <button
              type="button"
              title="复制路径"
              className="text-zinc-500 hover:text-zinc-200"
              onClick={() => {
                if (dir) {
                  void copyText(dir).then((ok) => {
                    if (ok) notify('success', '会话目录已复制')
                  })
                }
              }}
            >
              <Copy size={11} />
            </button>
            {isTauri() && (
              <button
                type="button"
                title="打开目录"
                className="text-zinc-500 hover:text-zinc-200"
                onClick={() => {
                  if (dir) {
                    invoke('reveal_session_dir', { path: dir }).catch(() => {
                      notify('error', '打开目录失败')
                    })
                  }
                }}
              >
                <FolderOpen size={11} />
              </button>
            )}
          </span>
        </>
      )}
    </div>
  )
}
