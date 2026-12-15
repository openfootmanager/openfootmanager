// The role each staged or previewed swap would leave the substitute with, as the engine says it.
import { useEffect, useRef, useState } from "react";

import { getRolesAfterSubstitutions, type SwapPair } from "../../../services/liveMatchService";
import type { PlayerRole } from "../../../store/types";

const keyOf = (pair: SwapPair) => `${pair.offId}>${pair.onId}`;

/**
 * A swap's role depends on the swaps made before it, so it is known by the whole chain up to it:
 * the same pair after a different chain is another question.
 */
const chainKeys = (pairs: readonly SwapPair[]) =>
  pairs.map((_, index) =>
    pairs
      .slice(0, index + 1)
      .map(keyOf)
      .join("|"),
  );

/**
 * `roleAfter(offId, onId)`: the engine's answer for that swap, or undefined until it comes (and
 * for a swap it refused). `pairs` are the swaps in the order they would be made, and the engine
 * is asked for the whole chain at once, so each answer meets the state the earlier ones leave
 * (a keeper already come on is in goal for the next). A chain is asked once; the answers are asked
 * again when `revision` changes, since a formation change or a substitution moves the slots and
 * the lines.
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

  const chain = pairs.map(keyOf).join("|");
  const keys = chainKeys(pairs);
  // `chain` and `revision` are the triggers: the effect asks for a chain not asked yet. An answer
  // that arrives after the generation moved on is dropped: it is about an older match.
  useEffect(() => {
    if (pairs.length === 0 || asked.current.has(chain)) return;
    asked.current.add(chain);
    void (async () => {
      try {
        const roles = await getRolesAfterSubstitutions(pairs);
        if (!mounted.current || seen.current.generation !== generation) return;
        setAnswers((before) => {
          const next = { ...(before.generation === generation ? before.roles : {}) };
          roles.forEach((role, index) => {
            if (role !== null) next[keys[index]] = role;
          });
          return { generation, roles: next };
        });
      } catch (error) {
        console.error("Roles after substitutions failed:", error);
      }
    })();
  }, [chain, revision]);

  const current: Record<string, PlayerRole> =
    answers.generation === generation ? answers.roles : {};
  const byPair = new Map(pairs.map((pair, index) => [keyOf(pair), current[keys[index]]]));
  return (offId, onId) => byPair.get(keyOf({ offId, onId }));
}
