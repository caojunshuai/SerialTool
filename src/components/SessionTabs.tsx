import { ExternalLink, Plus, X } from 'lucide-react'

import { invoke } from '../lib/ipc'
import { useStore } from '../lib/store'
import { cx } from './ui'

/**
 * 顶部会话标签栏（WindTerm 风格）：
 * 每个已打开会话一个 tab，带序号、会话名、状态块、弹出/关闭按钮。
 */
export function SessionTabs({ onNewProfile }: { onNewProfile: () => void }) {
  const sessions = useStore((s) => s.sessions)
  const activeId = useStore((s) => s.activeSessionId)
  const setActive = useStore((s) => s.setActiveSession)
  const closeSession = useStore((s) => s.closeSession)
  const notify = useStore((s) => s.notify)

  return (
    <div className="flex h-9 shrink-0 items-stretch border-b border-white/10 bg-[#282c34]">
      <div className="flex min-w-0 flex-1 items-stretch overflow-x-auto">
        {sessions.map((session, index) => {
          const active = session.id === activeId
          return (
            <div
              key={session.id}
              onClick={() => setActive(session.id)}
              className={cx(
                'group relative flex w-[176px] shrink-0 cursor-pointer items-center gap-1.5 border-r border-white/10 px-2.5 text-[11px] transition-colors',
                active
                  ? 'bg-[#2c313a] text-zinc-100'
                  : 'text-zinc-500 hover:bg-white/[0.04] hover:text-zinc-200',
              )}
              title={`${session.profileName} · ${session.portName} @ ${session.baudRate}`}
            >
              <span
                className={cx(
                  'h-1.5 w-1.5 shrink-0 rounded-[2px]',
                  session.connected
                    ? active
                      ? 'bg-sky-400'
                      : 'bg-emerald-500/70'
                    : 'bg-zinc-600',
                )}
              />
              <span className="min-w-0 flex-1 truncate font-mono">
                {index + 1}. {session.profileName}
              </span>
              <span className="flex shrink-0 items-center gap-0.5">
                <button
                  type="button"
                  title="在新窗口打开"
                  className="hidden text-zinc-500 hover:text-zinc-200 group-hover:block"
                  onClick={(event) => {
                    event.stopPropagation()
                    invoke('open_session_window', {
                      sessionId: session.id,
                    }).catch((err) => notify('error', String(err)))
                  }}
                >
                  <ExternalLink size={11} />
                </button>
                <button
                  type="button"
                  title="关闭会话"
                  className={cx(
                    'text-zinc-500 hover:text-red-300',
                    active ? 'block' : 'hidden group-hover:block',
                  )}
                  onClick={(event) => {
                    event.stopPropagation()
                    void closeSession(session.id)
                  }}
                >
                  <X size={12} />
                </button>
              </span>
              {active && (
                <span className="absolute inset-x-0 bottom-0 h-[2px] bg-sky-400" />
              )}
            </div>
          )
        })}

        <button
          type="button"
          onClick={onNewProfile}
          title="新建连接配置"
          className="flex w-9 shrink-0 items-center justify-center text-zinc-500 transition-colors hover:bg-white/[0.06] hover:text-zinc-200"
        >
          <Plus size={14} />
        </button>
      </div>

      <div className="flex shrink-0 items-center px-3 font-mono text-[10px] text-zinc-400">
        {sessions.length > 0 ? `${sessions.length} 个会话` : '无会话'}
      </div>
    </div>
  )
}
