import {
  type ButtonHTMLAttributes,
  type InputHTMLAttributes,
  type ReactNode,
  forwardRef,
  useEffect,
  useRef,
  useState,
} from 'react'
import { createPortal } from 'react-dom'
import { Check, ChevronDown, X } from 'lucide-react'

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
        'h-8 rounded-md border border-white/10 bg-black/30 px-2.5 text-xs text-zinc-100 outline-none transition-colors placeholder:text-zinc-500 focus:border-emerald-400/60 focus:ring-1 focus:ring-emerald-400/20 disabled:opacity-50',
        className,
      )}
      {...rest}
    />
  )
})

export interface SelectOption {
  value: string
  label: string
}

/**
 * 自绘下拉：原生 select 的弹层跟随系统浅色主题，和暗色界面割裂，
 * 这里用按钮 + Portal 弹层统一风格，并支持键盘上下/回车/Esc。
 */
export function Select({
  value,
  options,
  onChange,
  className,
  disabled,
  title,
  placeholder,
  searchable,
}: {
  value: string
  options: SelectOption[]
  onChange: (value: string) => void
  className?: string
  disabled?: boolean
  title?: string
  placeholder?: string
  /** 选项多时（如本机字体）在弹层顶部加搜索框 */
  searchable?: boolean
}) {
  const [open, setOpen] = useState(false)
  const [query, setQuery] = useState('')
  const [rect, setRect] = useState<{
    left: number
    top: number
    width: number
  } | null>(null)
  const triggerRef = useRef<HTMLButtonElement>(null)
  const menuRef = useRef<HTMLDivElement>(null)

  const current = options.find((option) => option.value === value)
  const visible =
    searchable && query.trim()
      ? options.filter((option) =>
          option.label.toLowerCase().includes(query.trim().toLowerCase()),
        )
      : options

  const openMenu = () => {
    const el = triggerRef.current
    if (!el) return
    const bound = el.getBoundingClientRect()
    const menuHeight = Math.min(
      options.length * 30 + 8 + (searchable ? 36 : 0),
      280,
    )
    const openUp = bound.bottom + menuHeight + 8 > window.innerHeight
    setRect({
      left: Math.min(bound.left, window.innerWidth - 220),
      top: openUp ? bound.top - menuHeight - 4 : bound.bottom + 4,
      width: Math.max(bound.width, 150),
    })
    setQuery('')
    setOpen(true)
  }

  useEffect(() => {
    if (!open) return
    const close = () => setOpen(false)
    const onPointerDown = (event: MouseEvent) => {
      const target = event.target as Node
      if (menuRef.current?.contains(target)) return
      if (triggerRef.current?.contains(target)) return
      close()
    }
    // 终端输出会不停滚自己的 viewport，捕获阶段的 scroll 一响就关闭；
    // 只有触发按钮所在容器滚动（菜单会错位）才需要关，菜单/终端自身滚动忽略。
    const onScroll = (event: Event) => {
      const target = event.target
      if (!(target instanceof Element)) {
        close()
        return
      }
      if (menuRef.current?.contains(target)) return
      if (triggerRef.current && target.contains(triggerRef.current)) close()
    }
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        event.stopPropagation()
        close()
        return
      }
      if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
        event.preventDefault()
        const index = visible.findIndex((option) => option.value === value)
        const step = event.key === 'ArrowDown' ? 1 : -1
        const next =
          visible[(index + step + visible.length) % visible.length]
        if (next) onChange(next.value)
        return
      }
      if (event.key === 'Enter') {
        event.preventDefault()
        close()
      }
    }
    window.addEventListener('mousedown', onPointerDown)
    window.addEventListener('keydown', onKeyDown, true)
    // 个别环境会发尺寸没变的 resize，只有真的变了才需要挪菜单
    const startWidth = window.innerWidth
    const startHeight = window.innerHeight
    const onResize = () => {
      if (
        window.innerWidth !== startWidth ||
        window.innerHeight !== startHeight
      ) {
        close()
      }
    }
    window.addEventListener('resize', onResize)
    window.addEventListener('scroll', onScroll, true)
    return () => {
      window.removeEventListener('mousedown', onPointerDown)
      window.removeEventListener('keydown', onKeyDown, true)
      window.removeEventListener('resize', onResize)
      window.removeEventListener('scroll', onScroll, true)
    }
  }, [open, options, value, onChange])

  return (
    <>
      <button
        ref={triggerRef}
        type="button"
        title={title}
        disabled={disabled}
        onClick={() => (open ? setOpen(false) : openMenu())}
        className={cx(
          'flex h-8 items-center justify-between gap-2 rounded-md border border-white/10 bg-black/30 px-2.5 text-xs text-zinc-100 outline-none transition-colors hover:border-white/20 disabled:pointer-events-none disabled:opacity-50',
          open && 'border-sky-400/50 bg-black/40',
          className,
        )}
      >
        <span className="truncate">{current?.label ?? placeholder ?? ''}</span>
        <ChevronDown
          size={13}
          className={cx(
            'shrink-0 text-zinc-500 transition-transform',
            open && 'rotate-180',
          )}
        />
      </button>

      {open &&
        rect &&
        createPortal(
          <div
            ref={menuRef}
            style={{
              position: 'fixed',
              left: rect.left,
              top: rect.top,
              minWidth: rect.width,
              zIndex: 90,
            }}
            className="rounded-md border border-white/10 bg-[#2c313a] p-1 shadow-2xl shadow-black/70"
          >
            {searchable && (
              <input
                autoFocus
                value={query}
                onChange={(event) => setQuery(event.target.value)}
                placeholder="搜索"
                spellCheck={false}
                className="mb-1 h-7 w-full rounded border border-white/10 bg-black/30 px-2 text-xs text-zinc-100 outline-none placeholder:text-zinc-500 focus:border-emerald-400/60"
              />
            )}
            <div
              className={
                searchable
                  ? 'max-h-[236px] overflow-y-auto'
                  : 'max-h-[272px] overflow-y-auto'
              }
            >
              {visible.map((option) => {
                const selected = option.value === value
                return (
                  <button
                    key={option.value}
                    type="button"
                    onClick={() => {
                      onChange(option.value)
                      setOpen(false)
                    }}
                    className={cx(
                      'flex w-full items-center justify-between gap-3 whitespace-nowrap rounded px-2 py-1.5 text-left text-xs transition-colors',
                      selected
                        ? 'bg-emerald-500/10 text-emerald-300'
                        : 'text-zinc-300 hover:bg-white/[0.07] hover:text-zinc-100',
                    )}
                  >
                    <span className="truncate">{option.label}</span>
                    {selected && <Check size={12} className="shrink-0" />}
                  </button>
                )
              })}
              {visible.length === 0 && (
                <div className="px-2 py-1.5 text-xs text-zinc-500">
                  无匹配
                </div>
              )}
            </div>
          </div>,
          document.body,
        )}
    </>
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
        {hint && <span className="font-normal text-zinc-500">{hint}</span>}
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
          <span className="mt-0.5 block text-[11px] leading-relaxed text-zinc-400">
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
  bodyClassName,
}: {
  open: boolean
  title: string
  subtitle?: string
  onClose: () => void
  children: ReactNode
  footer?: ReactNode
  width?: number
  /** 替换默认的正文容器样式（需要自定义布局时用，比如设置页的侧边栏） */
  bodyClassName?: string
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
        className="w-full overflow-hidden rounded-xl border border-white/10 bg-[#2c313a] shadow-2xl shadow-black/70"
        style={{ maxWidth: width }}
      >
        <div className="flex items-start justify-between gap-4 border-b border-white/10 px-5 py-3.5">
          <div className="min-w-0">
            <h2 className="text-sm font-semibold text-zinc-100">{title}</h2>
            {subtitle && (
              <p className="mt-0.5 text-[11px] text-zinc-400">{subtitle}</p>
            )}
          </div>
          <IconButton onClick={onClose} aria-label="关闭">
            <X size={15} />
          </IconButton>
        </div>
        <div
          className={
            bodyClassName ?? 'max-h-[68vh] overflow-y-auto px-5 py-4'
          }
        >
          {children}
        </div>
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

/** 应用内确认框，替代原生 window.confirm（原生弹窗样式割裂且返回值不可靠） */
export function ConfirmDialog({
  open,
  title,
  description,
  confirmText = '确定',
  cancelText = '取消',
  tone = 'danger',
  onConfirm,
  onClose,
}: {
  open: boolean
  title: string
  description: ReactNode
  confirmText?: string
  cancelText?: string
  tone?: 'danger' | 'primary'
  onConfirm: () => void
  onClose: () => void
}) {
  return (
    <Modal
      open={open}
      title={title}
      onClose={onClose}
      width={400}
      footer={
        <>
          <Button onClick={onClose}>{cancelText}</Button>
          <Button variant={tone} onClick={onConfirm}>
            {confirmText}
          </Button>
        </>
      }
    >
      <p className="text-xs leading-relaxed text-zinc-300">{description}</p>
    </Modal>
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

/**
 * 空状态 / 提示卡片：统一深色底 + 虚线边框 + 图标，
 * 避免把提示文字直接压在近黑背景上导致看不清。
 */
export function EmptyHint({
  icon,
  title,
  description,
  action,
  compact = false,
  className,
}: {
  icon: ReactNode
  title: string
  description?: ReactNode
  action?: ReactNode
  compact?: boolean
  className?: string
}) {
  return (
    <div
      className={cx(
        'flex flex-col items-center justify-center rounded-lg border border-dashed border-white/[0.09] bg-white/[0.025] text-center',
        compact ? 'mx-0.5 my-1.5 px-3 py-6' : 'px-8 py-10',
        className,
      )}
    >
      <div
        className={cx(
          'grid place-items-center rounded-full bg-white/[0.06] text-zinc-300',
          compact ? 'h-9 w-9' : 'h-12 w-12',
        )}
      >
        {icon}
      </div>
      <div
        className={cx(
          'mt-3 font-medium text-zinc-200',
          compact ? 'text-[12px]' : 'text-sm',
        )}
      >
        {title}
      </div>
      {description ? (
        <div
          className={cx(
            'mt-1.5 max-w-[280px] leading-relaxed text-zinc-400',
            compact ? 'text-[11px]' : 'text-xs',
          )}
        >
          {description}
        </div>
      ) : null}
      {action ? <div className="mt-4">{action}</div> : null}
    </div>
  )
}
