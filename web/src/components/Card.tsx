import { useId, type ReactNode } from 'react'

interface CardProps {
  title: string
  description?: string
  /** A card inside a group steps down from the group's own heading. */
  headingLevel?: 2 | 3
  children: ReactNode
}

/** One settings block: a surface card with a heading and an optional lead line. */
export function Card({ title, description, headingLevel = 2, children }: CardProps) {
  const headingId = useId()
  const Heading = headingLevel === 3 ? 'h3' : 'h2'

  return (
    <section
      aria-labelledby={headingId}
      className="rounded-2xl border border-border bg-sf-surface p-5 sm:p-6"
    >
      <Heading id={headingId} className="font-heading text-lg font-semibold tracking-tight">
        {title}
      </Heading>
      {description ? <p className="mt-1 text-sm text-sf-text-muted">{description}</p> : null}
      <div className="mt-4">{children}</div>
    </section>
  )
}
