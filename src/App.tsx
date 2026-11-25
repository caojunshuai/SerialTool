import { useEffect, useRef, useState } from 'react'
import { Plus, Terminal } from 'lucide-react'

import { MacroModal } from './components/MacroModal'
import { ProfileModal } from './components/ProfileModal'
import { SessionPane } from './components/SessionPane'
import { SessionTabs } from './components/SessionTabs'
import { SettingsModal } from './components/SettingsModal'
import { Sidebar } from './components/Sidebar'
import { StatusBar } from './components/StatusBar'
import { Toast } from './components/Toast'
import { Button, EmptyHint } from './components/ui'
import { useStore } from './lib/store'
import type { Macro, Profile } from './lib/types'

const SIDEBAR_DEFAULT = 290
const SIDEBAR_MIN = 240
const SIDEBAR_MAX = 560
/** 主区域至少保留的宽度 */
const MAIN_MIN_WIDTH = 420

function clampSidebarWidth(width: number): number {
  const upper = Math.max(
    SIDEBAR_MIN,
    Math.min(SIDEBAR_MAX, window.innerWidth - MAIN_MIN_WIDTH),
  )
  const value = Number.isFinite(width) ? width : SIDEBAR_DEFAULT
  return Math.round(Math.min(upper, Math.max(SIDEBAR_MIN, value)))
}

export default function App() {
  const ready = useStore((s) => s.ready)
  const init = useStore((s) => s.init)
  const sessions = useStore((s) => s.sessions)
  const activeSessionId = useStore((s) => s.activeSessionId)
  const macros = useStore((s) => s.macros)
  const loopingId = useStore((s) => s.loopingMacroId)
  const setLooping = useStore((s) => s.setLooping)
  const sendMacro = useStore((s) => s.sendMacro)
  const settingsWidth = useStore((s) => s.settings.sidebarWidth)
  const updateSettings = useStore((s) => s.updateSettings)
  const [sidebarWidth, setSidebarWidth] = useState(() =>
    clampSidebarWidth(settingsWidth ?? SIDEBAR_DEFAULT),
  )
  const resizingRef = useRef(false)

  const [profileModal, setProfileModal] = useState<{
    open: boolean
    profile: Profile | null
  }>({ open: false, profile: null })
  const [macroModal, setMacroModal] = useState<{
    open: boolean
    macro: Macro | null
  }>({ open: false, macro: null })
  const [settingsOpen, setSettingsOpen] = useState(false)

  useEffect(() => {
    void init()
  }, [init])

  // 启动加载完配置后同步侧栏宽度；窗口变窄时收回到允许范围
  useEffect(() => {
    setSidebarWidth(clampSidebarWidth(settingsWidth ?? SIDEBAR_DEFAULT))
  }, [settingsWidth])

  useEffect(() => {
    const onResize = () =>
      setSidebarWidth((width) => clampSidebarWidth(width))
    window.addEventListener('resize', onResize)
    return () => window.removeEventListener('resize', onResize)
  }, [])

  const commitSidebarWidth = (width: number) => {
    const next = clampSidebarWidth(width)
    setSidebarWidth(next)
    updateSettings({ sidebarWidth: next })
  }

  const startResize = (event: React.PointerEvent<HTMLDivElement>) => {
    if (event.button !== 0) return
    event.preventDefault()
    resizingRef.current = true
    event.currentTarget.setPointerCapture(event.pointerId)
    document.body.style.cursor = 'col-resize'
    document.body.style.userSelect = 'none'
  }

  const stopResize = () => {
    resizingRef.current = false
    document.body.style.cursor = ''
    document.body.style.userSelect = ''
  }

  const moveResize = (event: React.PointerEvent<HTMLDivElement>) => {
    if (!resizingRef.current) return
    setSidebarWidth(clampSidebarWidth(event.clientX))
  }

  const endResize = (event: React.PointerEvent<HTMLDivElement>) => {
    if (!resizingRef.current) return
    commitSidebarWidth(event.clientX)
    stopResize()
  }

  // 循环发送跟随当前会话
  useEffect(() => {
    if (!loopingId) return
    if (activeSessionId === null) {
      setLooping(null)
      return
    }
    const macro = macros.find((item) => item.id === loopingId)
    if (!macro || !macro.loopMs) {
      setLooping(null)
      return
    }
    void sendMacro(macro)
    const timer = setInterval(
      () => void sendMacro(macro),
      Math.max(50, macro.loopMs),
    )
    return () => clearInterval(timer)
  }, [loopingId, macros, activeSessionId, sendMacro, setLooping])

  // Ctrl+Tab / Ctrl+Shift+Tab 切换会话标签
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (!event.ctrlKey || event.key !== 'Tab') return
      event.preventDefault()
      event.stopPropagation()
      const state = useStore.getState()
      if (state.sessions.length < 2) return
      const index = state.sessions.findIndex(
        (item) => item.id === state.activeSessionId,
      )
      const step = event.shiftKey ? -1 : 1
      const next =
        state.sessions[
          (index + step + state.sessions.length) % state.sessions.length
        ]
      if (next) state.setActiveSession(next.id)
    }
    window.addEventListener('keydown', onKeyDown, true)
    return () => window.removeEventListener('keydown', onKeyDown, true)
  }, [])

  if (!ready) {
    return (
      <div className="grid h-full place-items-center bg-[#282c34] text-xs text-zinc-500">
        正在加载…
      </div>
    )
  }

  return (
    <div className="flex h-full min-h-0 flex-col bg-[#282c34]">
      <div className="flex min-h-0 flex-1">
        <Sidebar
          width={sidebarWidth}
          onOpenSettings={() => setSettingsOpen(true)}
          onEditProfile={(profile) =>
            setProfileModal({ open: true, profile })
          }
          onEditMacro={(macro) => setMacroModal({ open: true, macro })}
        />

        <div
          role="separator"
          aria-orientation="vertical"
          aria-label="调整侧栏宽度"
          title="拖动调整宽度，双击复位"
          onPointerDown={startResize}
          onPointerMove={moveResize}
          onPointerUp={endResize}
          onPointerCancel={stopResize}
          onDoubleClick={() => commitSidebarWidth(SIDEBAR_DEFAULT)}
          className="group relative w-[6px] shrink-0 cursor-col-resize touch-none select-none"
        >
          <span className="absolute inset-y-0 left-[2px] w-px bg-white/10 transition-colors group-hover:bg-emerald-400/60" />
        </div>

        <main className="flex min-w-0 flex-1 flex-col">
          <SessionTabs
            onNewProfile={() =>
              setProfileModal({ open: true, profile: null })
            }
          />
          <div className="relative min-h-0 flex-1">
            {sessions.length === 0 ? (
              <div className="grid h-full place-items-center px-6">
                <EmptyHint
                  className="w-full max-w-[420px]"
                  icon={<Terminal size={22} />}
                  title="还没有打开的连接"
                  action={
                    <Button
                      variant="primary"
                      onClick={() =>
                        setProfileModal({ open: true, profile: null })
                      }
                    >
                      <Plus size={13} />
                      新建连接配置
                    </Button>
                  }
                />
              </div>
            ) : (
              sessions.map((session) => (
                <div
                  key={session.id}
                  className={
                    session.id === activeSessionId
                      ? 'absolute inset-0'
                      : 'hidden'
                  }
                >
                  <SessionPane
                    session={session}
                    active={session.id === activeSessionId}
                  />
                </div>
              ))
            )}
          </div>
        </main>
      </div>

      <StatusBar />

      <ProfileModal
        open={profileModal.open}
        profile={profileModal.profile}
        onClose={() => setProfileModal({ open: false, profile: null })}
      />
      <MacroModal
        open={macroModal.open}
        macro={macroModal.macro}
        onClose={() => setMacroModal({ open: false, macro: null })}
      />
      <SettingsModal
        open={settingsOpen}
        onClose={() => setSettingsOpen(false)}
      />
      <Toast />
    </div>
  )
}
