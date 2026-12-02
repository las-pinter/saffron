import { useContext } from 'react'
import { AiStatusContext, type AiStatusValue } from './aiStatusContext'

/** The shared AI status of the settings page. */
export function useAiStatus(): AiStatusValue {
  return useContext(AiStatusContext)
}
