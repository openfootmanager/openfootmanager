// The role each staged or previewed swap would leave the substitute with, as the engine says it.
import { useCallback, useEffect, useRef, useState } from "react";

import { getRoleAfterSubstitution } from "../../../services/liveMatchService";
import type { PlayerRole } from "../../../store/types";

export interface SwapPair {
  offId: string;
  onId: string;
}

const keyOf = (pair: SwapPair) => `${pair.offId}>${pair.onId}`;

/**
 * `roleAfter(offId, onId)`: the engine's answer for that swap, or undefined until it comes (and
 * for a swap it refused). Each pair in `pairs` is asked once; the answers are asked again when
 * `revision` changes, since a formation change or a substitution moves the slots and the lines.
 */
export function useRolesAfterComingOn(
  pairs: readonly SwapPair[],
  revision: string,
): (offId: string, onId: string) => PlayerRole | undefined {
  // A generation, not the revision, says whose answer this is: a formation changed and changed
  // back returns to an earlier revision string whose slot rules may have moved in between, and a
  // late reply from the first visit must not pass for the second's.
  const [answers, setAnswers] = useState<{ generation: number; roles: Record<string, PlayerRole> }>(
    { generation: 0, roles: {} },
  );
  const asked = useRef(new Set<string>());
  const seen = useRef({ revision, generation: 0 });
  if (seen.current.revision !== revision) {
    seen.current = { revision, generation: seen.current.generation + 1 };
    asked.current = new Set();
  }
  const generation = seen.current.generation;

  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);

  const wanted = pairs.map(keyOf).join("|");
  // `wanted` and `revision` are the triggers: the effect asks for whatever has not been asked yet.
  // An answer that arrives after the generation moved on is dropped: it is about an older match.
  useEffect(() => {
    for (const pair of pairs) {
      const key = keyOf(pair);
      if (asked.current.has(key)) continue;
      asked.current.add(key);
      void (async () => {
        try {
          const role = await getRoleAfterSubstitution(pair.offId, pair.onId);
          if (!mounted.current || seen.current.generation !== generation) return;
          setAnswers((before) => ({
            generation,
            roles: { ...(before.generation === generation ? before.roles : {}), [key]: role },
          }));
        } catch (error) {
          console.error("Role after substitution failed:", error);
        }
      })();
    }
  }, [wanted, revision]);

  return useCallback(
    (offId: string, onId: string) =>
      answers.generation === generation ? answers.roles[keyOf({ offId, onId })] : undefined,
    [answers, generation],
  );
}
