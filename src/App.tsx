import { useEffect, useState } from 'react'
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

export default function App() {
  const ready = useStore((s) => s.ready)
  const init = useStore((s) => s.init)
  const sessions = useStore((s) => s.sessions)
  const activeSessionId = useStore((s) => s.activeSessionId)
  const macros = useStore((s) => s.macros)
  const loopingId = useStore((s) => s.loopingMacroId)
  const setLooping = useStore((s) => s.setLooping)
  const sendMacro = useStore((s) => s.sendMacro)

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
      <div className="grid h-full place-items-center bg-[#070a11] text-xs text-zinc-500">
        正在加载…
      </div>
    )
  }

  return (
    <div className="flex h-full min-h-0 flex-col bg-[#070a11]">
      <div className="flex min-h-0 flex-1">
        <Sidebar
          onOpenSettings={() => setSettingsOpen(true)}
          onEditProfile={(profile) =>
            setProfileModal({ open: true, profile })
          }
          onEditMacro={(macro) => setMacroModal({ open: true, macro })}
        />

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
                  description={
                    <>
                      从左侧「连接配置」点击一个串口开始，
                      <br />
                      打开的会话会出现在顶部标签栏。
                    </>
                  }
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
