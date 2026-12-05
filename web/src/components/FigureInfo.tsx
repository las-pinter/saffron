import {
  useCallback,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from 'react'
import { useTranslation } from 'react-i18next'
import { Info } from 'lucide-react'

/** The closer of the note that is open, so opening another closes it. */
let active: (() => void) | null = null

interface FigureInfoProps {
  /** What the explanation is about, for the button's accessible name. */
  label: string
  children: ReactNode
}

/**
 * A figure's explanation behind an info button. The panel is fixed, so a
 * table's scroll container cannot clip it, and it is clamped inside the
 * viewport, flipping above the figure when there is no room below.
 */
export function FigureInfo({ label, children }: FigureInfoProps) {
  const { t } = useTranslation()
  const [open, setOpen] = useState(false)
  const [at, setAt] = useState<{ top: number; left: number } | null>(null)
  const id = useId()
  const trigger = useRef<HTMLButtonElement>(null)
  const panel = useRef<HTMLDivElement>(null)

  const close = useCallback(() => {
    setOpen(false)
    setAt(null)
  }, [])
  const dismiss = useCallback(() => {
    if (active === close) active = null
    close()
  }, [close])

  useEffect(
    () => () => {
      if (active === close) active = null
    },
    [close],
  )

  useLayoutEffect(() => {
    if (!open) return
    function place() {
      const triggerRect = trigger.current?.getBoundingClientRect()
      if (!triggerRect) return
      const panelRect = panel.current?.getBoundingClientRect()
      const width = panelRect?.width || 288
      const height = panelRect?.height || 0
      const margin = 8
      const left = Math.min(
        Math.max(triggerRect.left, margin),
        document.documentElement.clientWidth - width - margin,
      )
      const below = triggerRect.bottom + 6
      const above = triggerRect.top - height - 6
      const top = below + height > window.innerHeight - margin ? above : below
      setAt({ top: Math.max(margin, top), left: Math.max(margin, left) })
    }
    place()
    let frame = 0
    function schedule() {
      cancelAnimationFrame(frame)
      frame = requestAnimationFrame(place)
    }
    window.addEventListener('scroll', schedule, { capture: true, passive: true })
    window.addEventListener('resize', schedule)
    return () => {
      cancelAnimationFrame(frame)
      window.removeEventListener('scroll', schedule, true)
      window.removeEventListener('resize', schedule)
    }
  }, [open])

  useEffect(() => {
    if (open) panel.current?.focus()
  }, [open])

  useEffect(() => {
    if (!open) return
    function mouseDown(event: MouseEvent) {
      const target = event.target as Node
      if (trigger.current?.contains(target) || panel.current?.contains(target)) return
      dismiss()
    }
    function escape(event: KeyboardEvent) {
      if (event.key !== 'Escape') return
      dismiss()
      trigger.current?.focus()
    }
    document.addEventListener('mousedown', mouseDown)
    document.addEventListener('keydown', escape)
    return () => {
      document.removeEventListener('mousedown', mouseDown)
      document.removeEventListener('keydown', escape)
    }
  }, [open, dismiss])

  function toggle() {
    if (open) {
      dismiss()
      return
    }
    if (active && active !== close) active()
    active = close
    setOpen(true)
  }

  return (
    <>
      <button
        ref={trigger}
        type="button"
        aria-label={t('common.about', { label })}
        aria-expanded={open}
        aria-controls={open ? id : undefined}
        aria-describedby={open ? id : undefined}
        onClick={toggle}
        className="inline-flex size-6 shrink-0 items-center justify-center rounded-full border border-sf-border text-sf-text-muted hover:text-foreground"
      >
        <Info aria-hidden="true" className="size-4" />
      </button>
      {open ? (
        <div
          ref={panel}
          id={id}
          role="note"
          tabIndex={-1}
          style={{
            top: at?.top ?? 0,
            left: at?.left ?? 0,
            visibility: at ? undefined : 'hidden',
          }}
          className="fixed z-50 w-72 max-w-[calc(100vw-2rem)] rounded-xl border border-border bg-sf-surface p-3 text-xs leading-relaxed text-sf-text-secondary shadow-lg"
        >
          {children}
        </div>
      ) : null}
    </>
  )
}
