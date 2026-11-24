import {
  ExternalLink,
  Loader2,
  Pencil,
  Plus,
  Repeat,
  Settings,
  Square,
  Trash2,
  X,
  Zap,
} from 'lucide-react'

import { appendLabel } from '../lib/format'
import { invoke } from '../lib/ipc'
import { useStore } from '../lib/store'
import type { Macro, Parity, Profile, SessionMeta } from '../lib/types'
import { Badge, cx, IconButton } from './ui'

function parityLetter(parity: Parity): string {
  return (
    {
      none: 'N',
      odd: 'O',
      even: 'E',
    } as Record<Parity, string>
  )[parity]
}

function SectionHeader({
  title,
  count,
  hint,
  onAdd,
}: {
  title: string
  count: number
  hint?: string
  onAdd?: () => void
}) {
  return (
    <div className="flex h-9 shrink-0 items-center justify-between px-3">
      <div className="flex items-center gap-1.5">
        <span className="text-[11px] font-semibold uppercase tracking-wider text-zinc-500">
          {title}
        </span>
        <span className="rounded bg-white/[0.06] px-1 font-mono text-[10px] leading-4 text-zinc-500">
          {count}
        </span>
        {hint && <span className="text-[10px] text-zinc-700">{hint}</span>}
      </div>
      {onAdd && (
        <button
          type="button"
          onClick={onAdd}
          title="新增"
          className="flex h-6 w-6 items-center justify-center rounded text-zinc-500 transition-colors hover:bg-white/[0.08] hover:text-zinc-100"
        >
          <Plus size={14} />
        </button>
      )}
    </div>
  )
}

function ProfileCard({
  profile,
  onEdit,
}: {
  profile: Profile
  onEdit: () => void
}) {
  const openProfile = useStore((s) => s.openProfile)
  const deleteProfile = useStore((s) => s.deleteProfile)
  const sessions = useStore((s) => s.sessions)
  const connecting = useStore((s) =>
    s.connectingProfileIds.includes(profile.id),
  )

  const session = sessions.find((item) => item.profileId === profile.id)

  return (
    <div
      onClick={() => void openProfile(profile.id)}
      className={cx(
        'group relative mb-1 cursor-pointer rounded-lg border px-2.5 py-2 transition-colors',
        session
          ? 'border-emerald-400/30 bg-emerald-400/[0.06]'
          : 'border-transparent hover:border-white/10 hover:bg-white/[0.04]',
      )}
      title={session ? '点击切换到该会话' : '点击打开连接'}
    >
      <div className="flex items-center gap-1.5 pr-14">
        <span className="truncate text-xs font-medium text-zinc-200">
          {profile.name}
        </span>
        {statusDot(session, connecting)}
      </div>
      <div className="mt-0.5 flex items-center gap-1 font-mono text-[10px] text-zinc-500">
        <span className="truncate">{profile.portName}</span>
        <span className="text-zinc-700">·</span>
        <span>{profile.baudRate}</span>
        <span className="text-zinc-700">·</span>
        <span>
          {profile.dataBits}
          {parityLetter(profile.parity)}
          {profile.stopBits}
        </span>
      </div>
      <div className="absolute right-1 top-1.5 hidden items-center gap-0.5 group-hover:flex">
        <IconButton
          title="编辑"
          onClick={(event) => {
            event.stopPropagation()
            onEdit()
          }}
          className="h-6 w-6"
        >
          <Pencil size={12} />
        </IconButton>
        <IconButton
          title="删除"
          onClick={(event) => {
            event.stopPropagation()
            if (window.confirm(`删除连接配置「${profile.name}」？`)) {
              void deleteProfile(profile.id)
            }
          }}
          className="h-6 w-6 hover:text-red-300"
        >
          <Trash2 size={12} />
        </IconButton>
      </div>
    </div>
  )
}

function statusDot(session: SessionMeta | undefined, connecting: boolean) {
  if (connecting) {
    return <Loader2 size={11} className="shrink-0 animate-spin text-sky-400" />
  }
  if (session) {
    return (
      <span className="h-1.5 w-1.5 shrink-0 rounded-full bg-emerald-400" />
    )
  }
  return null
}

function SessionCard({
  session,
  active,
}: {
  session: SessionMeta
  active: boolean
}) {
  const setActiveSession = useStore((s) => s.setActiveSession)
  const closeSession = useStore((s) => s.closeSession)
  const notify = useStore((s) => s.notify)

  return (
    <div
      onClick={() => setActiveSession(session.id)}
      className={cx(
        'group relative mb-1 cursor-pointer rounded-lg border px-2.5 py-2 transition-colors',
        active
          ? 'border-sky-400/30 bg-sky-400/[0.07]'
          : 'border-transparent hover:border-white/10 hover:bg-white/[0.04]',
      )}
    >
      <div className="flex items-center gap-1.5 pr-14">
        <span className="h-1.5 w-1.5 shrink-0 rounded-full bg-emerald-400" />
        <span className="truncate text-xs font-medium text-zinc-200">
          {session.profileName}
        </span>
      </div>
      <div className="mt-0.5 truncate font-mono text-[10px] text-zinc-500">
        {session.portName} @ {session.baudRate}
      </div>
      <div className="absolute right-1 top-1.5 hidden items-center gap-0.5 group-hover:flex">
        <IconButton
          title="在新窗口打开"
          onClick={(event) => {
            event.stopPropagation()
            invoke('open_session_window', { sessionId: session.id }).catch(
              (err) => notify('error', String(err)),
            )
          }}
          className="h-6 w-6"
        >
          <ExternalLink size={12} />
        </IconButton>
        <IconButton
          title="关闭会话"
          onClick={(event) => {
            event.stopPropagation()
            void closeSession(session.id)
          }}
          className="h-6 w-6 hover:text-red-300"
        >
          <X size={12} />
        </IconButton>
      </div>
    </div>
  )
}

function MacroCard({ macro, onEdit }: { macro: Macro; onEdit: () => void }) {
  const sendMacro = useStore((s) => s.sendMacro)
  const deleteMacro = useStore((s) => s.deleteMacro)
  const loopingId = useStore((s) => s.loopingMacroId)
  const setLooping = useStore((s) => s.setLooping)
  const hasActive = useStore((s) => s.activeSessionId !== null)
  const looping = loopingId === macro.id

  const preview =
    macro.format === 'hex'
      ? macro.payload
      : macro.payload.replace(/\s+/g, ' ') + appendLabel(macro.append)

  return (
    <div
      onClick={() => void sendMacro(macro)}
      className={cx(
        'group relative mb-1 cursor-pointer rounded-lg border border-transparent px-2.5 py-2 transition-colors hover:border-white/10 hover:bg-white/[0.04]',
        looping && 'border-sky-400/30 bg-sky-400/[0.06]',
      )}
      title={hasActive ? '点击发送到当前会话' : '请先打开一个连接'}
    >
      <div className="flex items-center gap-1.5 pr-16">
        <Zap size={11} className="shrink-0 text-emerald-400/70" />
        <span className="truncate text-xs font-medium text-zinc-200">
          {macro.name}
        </span>
        <Badge tone={macro.format === 'hex' ? 'amber' : 'zinc'}>
          {macro.format === 'hex' ? 'HEX' : 'TEXT'}
        </Badge>
        {macro.loopMs ? <Badge tone="sky">循环 {macro.loopMs}ms</Badge> : null}
      </div>
      <div className="mt-0.5 truncate font-mono text-[10px] text-zinc-500">
        {preview}
      </div>
      <div className="absolute right-1 top-1.5 hidden items-center gap-0.5 group-hover:flex">
        {macro.loopMs ? (
          <IconButton
            title={looping ? '停止循环' : '循环发送'}
            onClick={(event) => {
              event.stopPropagation()
              setLooping(looping ? null : macro.id)
            }}
            className={cx('h-6 w-6', looping && 'text-sky-300')}
          >
            {looping ? <Square size={12} /> : <Repeat size={12} />}
          </IconButton>
        ) : null}
        <IconButton
          title="编辑"
          onClick={(event) => {
            event.stopPropagation()
            onEdit()
          }}
          className="h-6 w-6"
        >
          <Pencil size={12} />
        </IconButton>
        <IconButton
          title="删除"
          onClick={(event) => {
            event.stopPropagation()
            if (window.confirm(`删除快捷命令「${macro.name}」？`)) {
              void deleteMacro(macro.id)
            }
          }}
          className="h-6 w-6 hover:text-red-300"
        >
          <Trash2 size={12} />
        </IconButton>
      </div>
    </div>
  )
}

export function Sidebar({
  onOpenSettings,
  onEditProfile,
  onEditMacro,
}: {
  onOpenSettings: () => void
  onEditProfile: (profile: Profile | null) => void
  onEditMacro: (macro: Macro | null) => void
}) {
  const profiles = useStore((s) => s.profiles)
  const macros = useStore((s) => s.macros)
  const sessions = useStore((s) => s.sessions)
  const activeSessionId = useStore((s) => s.activeSessionId)

  return (
    <aside className="flex w-[290px] shrink-0 flex-col border-r border-white/10 bg-[#090d15]">
      <div className="flex h-10 shrink-0 items-center justify-between border-b border-white/5 px-3">
        <div className="flex select-none items-center gap-2">
          <div className="grid h-5 w-5 place-items-center rounded bg-gradient-to-br from-emerald-400 to-sky-500 text-[9px] font-black text-[#04131a]">
            ST
          </div>
          <span className="text-[12px] font-semibold tracking-wide text-zinc-200">
            SerialTool
          </span>
        </div>
        <IconButton title="设置" onClick={onOpenSettings}>
          <Settings size={14} />
        </IconButton>
      </div>

      <SectionHeader
        title="连接配置"
        count={profiles.length}
        onAdd={() => onEditProfile(null)}
      />
      <div className="min-h-0 flex-[1.3] overflow-y-auto px-2">
        {profiles.length === 0 ? (
          <div className="px-2 py-5 text-center text-[11px] leading-relaxed text-zinc-600">
            还没有连接配置
            <br />
            <span className="text-zinc-700">点击右上角 + 新建</span>
          </div>
        ) : (
          profiles.map((profile) => (
            <ProfileCard
              key={profile.id}
              profile={profile}
              onEdit={() => onEditProfile(profile)}
            />
          ))
        )}
      </div>

      <SectionHeader title="已打开" count={sessions.length} />
      <div className="min-h-0 flex-1 overflow-y-auto px-2">
        {sessions.length === 0 ? (
          <div className="px-2 py-4 text-center text-[11px] leading-relaxed text-zinc-600">
            暂无打开的连接
            <br />
            <span className="text-zinc-700">点击上方配置即可连接</span>
          </div>
        ) : (
          sessions.map((session) => (
            <SessionCard
              key={session.id}
              session={session}
              active={session.id === activeSessionId}
            />
          ))
        )}
      </div>

      <SectionHeader
        title="快捷发送"
        count={macros.length}
        hint="Ctrl+1~9"
        onAdd={() => onEditMacro(null)}
      />
      <div className="min-h-0 flex-1 overflow-y-auto px-2">
        {macros.length === 0 ? (
          <div className="px-2 py-4 text-center text-[11px] leading-relaxed text-zinc-600">
            还没有快捷命令
            <br />
            <span className="text-zinc-700">点击右上角 + 新建</span>
          </div>
        ) : (
          macros.map((macro) => (
            <MacroCard
              key={macro.id}
              macro={macro}
              onEdit={() => onEditMacro(macro)}
            />
          ))
        )}
      </div>

      <div className="shrink-0 border-t border-white/10 px-3 py-2 text-[10px] leading-relaxed text-zinc-600">
        可同时打开多个会话 · 悬停会话可弹出独立窗口
      </div>
    </aside>
  )
}
