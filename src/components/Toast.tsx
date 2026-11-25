import { createPortal } from 'react-dom'
import { CircleCheck, CircleX, Info, X } from 'lucide-react'

import { useStore } from '../lib/store'
import { cx } from './ui'

export function Toast() {
  const toast = useStore((s) => s.toast)
  const dismiss = useStore((s) => s.dismissToast)
  if (!toast) return null

  const tone =
    toast.kind === 'error'
      ? 'border-red-500/30 bg-toast-error/95 text-toast-error-fg'
      : toast.kind === 'success'
        ? 'border-emerald-500/30 bg-toast-success/95 text-toast-success-fg'
        : 'border-sky-500/30 bg-toast-info/95 text-toast-info-fg'

  return createPortal(
    <div className="pointer-events-none fixed inset-x-0 bottom-10 z-[70] flex justify-center px-4">
      <div
        className={cx(
          'pointer-events-auto flex max-w-[760px] items-start gap-2 rounded-lg border px-3 py-2 text-xs shadow-xl shadow-black/60 backdrop-blur',
          tone,
        )}
      >
        {toast.kind === 'error' ? (
          <CircleX size={14} className="mt-px shrink-0" />
        ) : toast.kind === 'success' ? (
          <CircleCheck size={14} className="mt-px shrink-0" />
        ) : (
          <Info size={14} className="mt-px shrink-0" />
        )}
        <span className="break-all leading-relaxed">{toast.text}</span>
        <button
          type="button"
          onClick={dismiss}
          className="ml-1 opacity-60 transition-opacity hover:opacity-100"
          aria-label="关闭"
        >
          <X size={12} />
        </button>
      </div>
    </div>,
    document.body,
  )
}
