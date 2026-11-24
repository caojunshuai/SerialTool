import {
  type ButtonHTMLAttributes,
  type InputHTMLAttributes,
  type ReactNode,
  type SelectHTMLAttributes,
  forwardRef,
  useEffect,
} from 'react'
import { createPortal } from 'react-dom'
import { X } from 'lucide-react'

export function cx(...parts: (string | false | null | undefined)[]): string {
  return parts.filter(Boolean).join(' ')
}

type Variant = 'primary' | 'subtle' | 'ghost' | 'danger' | 'accent'

const variantClass: Record<Variant, string> = {
  primary:
    'bg-emerald-500 text-emerald-950 hover:bg-emerald-400 font-semibold shadow-sm shadow-emerald-500/20',
  subtle:
    'bg-white/[0.06] text-zinc-200 hover:bg-white/[0.12] border border-white/10',
  ghost: 'text-zinc-400 hover:text-zinc-100 hover:bg-white/[0.07]',
  danger:
    'bg-red-500/15 text-red-300 hover:bg-red-500/25 border border-red-500/20',
  accent:
    'bg-sky-500/15 text-sky-300 hover:bg-sky-500/25 border border-sky-500/25',
}

export function Button({
  variant = 'subtle',
  className,
  type = 'button',
  ...rest
}: ButtonHTMLAttributes<HTMLButtonElement> & { variant?: Variant }) {
  return (
    <button
      type={type}
      className={cx(
        'inline-flex h-8 shrink-0 items-center justify-center gap-1.5 rounded-md px-3 text-xs transition-colors disabled:pointer-events-none disabled:opacity-40',
        variantClass[variant],
        className,
      )}
      {...rest}
    />
  )
}

export function IconButton({
  className,
  type = 'button',
  ...rest
}: ButtonHTMLAttributes<HTMLButtonElement>) {
  return (
    <button
      type={type}
      className={cx(
        'inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-md text-zinc-400 transition-colors hover:bg-white/[0.08] hover:text-zinc-100 disabled:pointer-events-none disabled:opacity-40',
        className,
      )}
      {...rest}
    />
  )
}

export const Input = forwardRef<
  HTMLInputElement,
  InputHTMLAttributes<HTMLInputElement>
>(function Input({ className, ...rest }, ref) {
  return (
    <input
      ref={ref}
      className={cx(
        'h-8 rounded-md border border-white/10 bg-black/30 px-2.5 text-xs text-zinc-100 outline-none transition-colors placeholder:text-zinc-600 focus:border-emerald-400/60 focus:ring-1 focus:ring-emerald-400/20 disabled:opacity-50',
        className,
      )}
      {...rest}
    />
  )
})

export function Select({
  className,
  children,
  ...rest
}: SelectHTMLAttributes<HTMLSelectElement>) {
  return (
    <select
      className={cx(
        'h-8 rounded-md border border-white/10 bg-black/30 px-2.5 pr-7 text-xs text-zinc-100 outline-none transition-colors focus:border-emerald-400/60 focus:ring-1 focus:ring-emerald-400/20 disabled:opacity-50',
        className,
      )}
      {...rest}
    >
      {children}
    </select>
  )
}

export function Field({
  label,
  hint,
  children,
  className,
}: {
  label: string
  hint?: string
  children: ReactNode
  className?: string
}) {
  return (
    <label className={cx('block', className)}>
      <span className="mb-1 flex items-center gap-1.5 text-[11px] font-medium text-zinc-400">
        {label}
        {hint && <span className="font-normal text-zinc-600">{hint}</span>}
      </span>
      {children}
    </label>
  )
}

export function Toggle({
  checked,
  onChange,
  label,
  description,
}: {
  checked: boolean
  onChange: (value: boolean) => void
  label: string
  description?: string
}) {
  return (
    <button
      type="button"
      onClick={() => onChange(!checked)}
      className="flex w-full items-start gap-3 rounded-lg px-1 py-1.5 text-left transition-colors hover:bg-white/[0.03]"
    >
      <span
        className={cx(
          'relative mt-0.5 h-[18px] w-8 shrink-0 rounded-full transition-colors',
          checked ? 'bg-emerald-500' : 'bg-white/15',
        )}
      >
        <span
          className={cx(
            'absolute top-[2px] h-3.5 w-3.5 rounded-full bg-white shadow-sm transition-transform',
            checked ? 'translate-x-[16px]' : 'translate-x-[2px]',
          )}
        />
      </span>
      <span className="min-w-0">
        <span className="block text-xs font-medium text-zinc-200">{label}</span>
        {description && (
          <span className="mt-0.5 block text-[11px] leading-relaxed text-zinc-500">
            {description}
          </span>
        )}
      </span>
    </button>
  )
}

export function Modal({
  open,
  title,
  subtitle,
  onClose,
  children,
  footer,
  width = 560,
}: {
  open: boolean
  title: string
  subtitle?: string
  onClose: () => void
  children: ReactNode
  footer?: ReactNode
  width?: number
}) {
  useEffect(() => {
    if (!open) return
    const onKey = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        event.stopPropagation()
        onClose()
      }
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [open, onClose])

  if (!open) return null

  return createPortal(
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/65 p-6 backdrop-blur-sm"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) onClose()
      }}
    >
      <div
        className="w-full overflow-hidden rounded-xl border border-white/10 bg-[#0f1420] shadow-2xl shadow-black/70"
        style={{ maxWidth: width }}
      >
        <div className="flex items-start justify-between gap-4 border-b border-white/10 px-5 py-3.5">
          <div className="min-w-0">
            <h2 className="text-sm font-semibold text-zinc-100">{title}</h2>
            {subtitle && (
              <p className="mt-0.5 text-[11px] text-zinc-500">{subtitle}</p>
            )}
          </div>
          <IconButton onClick={onClose} aria-label="关闭">
            <X size={15} />
          </IconButton>
        </div>
        <div className="max-h-[68vh] overflow-y-auto px-5 py-4">{children}</div>
        {footer && (
          <div className="flex items-center justify-end gap-2 border-t border-white/10 bg-black/20 px-5 py-3">
            {footer}
          </div>
        )}
      </div>
    </div>,
    document.body,
  )
}

export function Badge({
  children,
  tone = 'zinc',
}: {
  children: ReactNode
  tone?: 'zinc' | 'emerald' | 'sky' | 'amber'
}) {
  const tones: Record<string, string> = {
    zinc: 'bg-white/[0.06] text-zinc-400 border-white/10',
    emerald: 'bg-emerald-500/10 text-emerald-300 border-emerald-500/20',
    sky: 'bg-sky-500/10 text-sky-300 border-sky-500/20',
    amber: 'bg-amber-500/10 text-amber-300 border-amber-500/20',
  }
  return (
    <span
      className={cx(
        'inline-flex h-[18px] items-center rounded border px-1.5 font-mono text-[10px] leading-none',
        tones[tone],
      )}
    >
      {children}
    </span>
  )
}
