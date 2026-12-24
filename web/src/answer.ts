/** A command's answer as an object (the session answers JSON text), or null. */
export function answerOf(answer: unknown): Record<string, unknown> | null {
  if (answer && typeof answer === 'object') return answer as Record<string, unknown>
  if (typeof answer !== 'string') return null
  try {
    const parsed: unknown = JSON.parse(answer)
    return parsed && typeof parsed === 'object' ? (parsed as Record<string, unknown>) : null
  } catch {
    return null
  }
}
