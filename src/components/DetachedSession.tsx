import { useEffect, useState } from 'react'

import { SessionPane } from './SessionPane'
import { Toast } from './Toast'
import { invoke } from '../lib/ipc'
import { useStore } from '../lib/store'
import type { SessionInfo, SessionMeta } from '../lib/types'

/**
 * 独立窗口视图：只渲染一个会话（不带侧栏）。
 * 由主窗口的「在新窗口打开」通过 window label + `?session=<id>` 拉起。
 */
export function DetachedSession({ sessionId }: { sessionId: number }) {
  const ready = useStore((s) => s.ready)
  const init = useStore((s) => s.init)
  const notify = useStore((s) => s.notify)
  const [session, setSession] = useState<SessionMeta | null>(null)
  const [failed, setFailed] = useState(false)

  useEffect(() => {
    void init()
  }, [init])

  useEffect(() => {
    if (!ready) return
    let cancelled = false
    const load = async () => {
      try {
        const info = await invoke<SessionInfo>('get_session', { sessionId })
        if (cancelled) return
        setSession({
          id: info.id,
          profileId: '',
          profileName: info.profileName,
          portName: info.portName,
          baudRate: info.baudRate,
          sessionDir: info.sessionDir,
          interactive: info.interactive,
          connected: info.connected,
          recording: info.recording,
        })
      } catch (err) {
        if (cancelled) return
        setFailed(true)
        notify('error', `会话不可用: ${String(err)}`)
      }
    }
    void load()
    return () => {
      cancelled = true
    }
  }, [ready, sessionId, notify])

  if (!ready || (!session && !failed)) {
    return (
      <div className="grid h-full place-items-center bg-[#282c34] text-xs text-zinc-400">
        正在连接会话…
      </div>
    )
  }

  if (!session) {
    return (
      <div className="flex h-full flex-col bg-[#282c34]">
        <div className="grid flex-1 place-items-center text-xs text-zinc-400">
          会话不存在或已关闭
        </div>
        <Toast />
      </div>
    )
  }

  return (
    <div className="flex h-full flex-col bg-[#282c34]">
      <div className="relative min-h-0 flex-1">
        <SessionPane key={session.id} session={session} active />
      </div>
      <Toast />
    </div>
  )
}
