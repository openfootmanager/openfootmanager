import { ATTENTION_PRIORITIES } from "../store/generated/GameRules";

/**
 * Whether a message is important enough to be listed in the digest and to pause an advance. The
 * list is the backend's `MessagePriority::needs_attention` (domain), which the advance pause reads.
 * A message carries its priority as a plain string, so this takes one.
 */
export function needsAttention(priority: string): boolean {
  return ATTENTION_PRIORITIES.some((attention) => attention === priority);
}
