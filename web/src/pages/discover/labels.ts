/** Page vocabulary: a stored value under its translation key, or the raw value. */

/** A kind, class, or region named by its translation key; an unknown value stays raw. */
export function label(t: (key: string) => string, group: string, value: string): string {
  const key = `${group}.${value}`
  const text = t(key)
  return text === key ? value : text
}
