/** Whether `value` is a search price the server would refuse. */
export function invalidSearchPrice(value: string, max: string): boolean {
  const text = value.trim()
  if (text === '') return false
  if (!/^\d+(\.\d+)?$/.test(text)) return true
  const price = Number(text)
  return price > Number(max)
}
