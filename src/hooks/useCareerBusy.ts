import { useCallback, useRef, useState } from "react";

import { useGameStore } from "../store/gameStore";

/**
 * Only operations begun in the open career keep its controls busy. Each completion
 * releases its own operation, even if another career has opened in the meantime.
 */
export function useCareerBusy(): { busy: boolean; begin: () => () => void } {
  const careerEpoch = useGameStore((state) => state.careerEpoch);
  const [operations, setOperations] = useState<Array<{ id: number; epoch: number }>>([]);
  const nextId = useRef(0);

  /** Starts an operation; the function it returns ends it. */
  const begin = useCallback(() => {
    const operation = { id: nextId.current++, epoch: useGameStore.getState().careerEpoch };
    setOperations((current) => [...current, operation]);
    return () => setOperations((current) => current.filter((held) => held.id !== operation.id));
  }, []);

  return { busy: operations.some((held) => held.epoch === careerEpoch), begin };
}
