/** Whether `value` is a reply budget the server would refuse. */
export function invalidBudget(value: string, max: number): boolean {
  const text = value.trim()
  if (text === '') return false
  if (!/^\d+$/.test(text)) return true
  const tokens = Number(text)
  return tokens < 1 || tokens > max
}
