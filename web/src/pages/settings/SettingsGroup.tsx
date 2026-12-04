import { useId, type ReactNode } from 'react'

interface SettingsGroupProps {
  title: string
  description: string
  children: ReactNode
}

/** One area of the settings page, holding the cards that belong together. */
export function SettingsGroup({ title, description, children }: SettingsGroupProps) {
  const headingId = useId()
  const descriptionId = useId()

  return (
    <section aria-labelledby={headingId} aria-describedby={descriptionId} className="space-y-4">
      <div>
        <h2 id={headingId} className="font-heading text-xl font-semibold tracking-tight">
          {title}
        </h2>
        <p id={descriptionId} className="mt-1 text-sm text-sf-text-muted">
          {description}
        </p>
      </div>
      <div className="space-y-6">{children}</div>
    </section>
  )
}
