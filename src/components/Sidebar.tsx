import { useState } from 'react'
import {
  Loader2,
  Pencil,
  Plug,
  Plus,
  Repeat,
  Settings,
  Square,
  Trash2,
  Zap,
} from 'lucide-react'

import { appendLabel } from '../lib/format'
import { useStore } from '../lib/store'
import type { Macro, Parity, Profile, SessionMeta } from '../lib/types'
import { Badge, ConfirmDialog, cx, EmptyHint, IconButton } from './ui'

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
        <span className="text-[11px] font-semibold uppercase tracking-wider text-zinc-400">
          {title}
        </span>
        <span className="rounded bg-white/[0.06] px-1 font-mono text-[10px] leading-4 text-zinc-400">
          {count}
        </span>
        {hint && <span className="text-[10px] text-zinc-500">{hint}</span>}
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
  onDelete,
}: {
  profile: Profile
  onEdit: () => void
  onDelete: () => void
}) {
  const openProfile = useStore((s) => s.openProfile)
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
      <div className="mt-0.5 flex items-center gap-1 font-mono text-[10px] text-zinc-400">
        <span className="truncate">{profile.portName}</span>
        <span className="text-zinc-600">·</span>
        <span>{profile.baudRate}</span>
        <span className="text-zinc-600">·</span>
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
            onDelete()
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

function MacroCard({
  macro,
  onEdit,
  onDelete,
}: {
  macro: Macro
  onEdit: () => void
  onDelete: () => void
}) {
  const sendMacro = useStore((s) => s.sendMacro)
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
      <div className="mt-0.5 truncate font-mono text-[10px] text-zinc-400">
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
            onDelete()
          }}
          className="h-6 w-6 hover:text-red-300"
        >
          <Trash2 size={12} />
        </IconButton>
      </div>
    </div>
  )
}

type PendingDelete =
  | { kind: 'profile'; profile: Profile }
  | { kind: 'macro'; macro: Macro }

export function Sidebar({
  width,
  onOpenSettings,
  onEditProfile,
  onEditMacro,
}: {
  width: number
  onOpenSettings: () => void
  onEditProfile: (profile: Profile | null) => void
  onEditMacro: (macro: Macro | null) => void
}) {
  const profiles = useStore((s) => s.profiles)
  const macros = useStore((s) => s.macros)
  const deleteProfile = useStore((s) => s.deleteProfile)
  const deleteMacro = useStore((s) => s.deleteMacro)
  const [pendingDelete, setPendingDelete] = useState<PendingDelete | null>(null)

  const confirmDelete = () => {
    if (!pendingDelete) return
    if (pendingDelete.kind === 'profile') {
      void deleteProfile(pendingDelete.profile.id)
    } else {
      void deleteMacro(pendingDelete.macro.id)
    }
    setPendingDelete(null)
  }

  return (
    <aside
      style={{ width }}
      className="flex shrink-0 flex-col bg-[#21252b]"
    >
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
      <div className="min-h-0 flex-1 overflow-y-auto px-2">
        {profiles.length === 0 ? (
          <EmptyHint
            compact
            icon={<Plug size={15} />}
            title="还没有连接配置"
          />
        ) : (
          profiles.map((profile) => (
            <ProfileCard
              key={profile.id}
              profile={profile}
              onEdit={() => onEditProfile(profile)}
              onDelete={() => setPendingDelete({ kind: 'profile', profile })}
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
          <EmptyHint
            compact
            icon={<Zap size={15} />}
            title="还没有快捷命令"
          />
        ) : (
          macros.map((macro) => (
            <MacroCard
              key={macro.id}
              macro={macro}
              onEdit={() => onEditMacro(macro)}
              onDelete={() => setPendingDelete({ kind: 'macro', macro })}
            />
          ))
        )}
      </div>

      <ConfirmDialog
        open={pendingDelete !== null}
        title={
          pendingDelete?.kind === 'macro' ? '删除快捷命令' : '删除连接配置'
        }
        description={
          pendingDelete?.kind === 'macro'
            ? `「${pendingDelete.macro.name}」将被删除，此操作无法撤销。`
            : pendingDelete?.kind === 'profile'
              ? `「${pendingDelete.profile.name}」将被删除，此操作无法撤销。`
              : ''
        }
        confirmText="删除"
        onConfirm={confirmDelete}
        onClose={() => setPendingDelete(null)}
      />
    </aside>
  )
}
