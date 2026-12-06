import { useCallback, useRef, useState } from "react";

/** 一次阵容改动的前一状态：撤销时重放它。 */
export interface UndoSnapshot {
  startingXiIds: string[];
  formation: string;
  slotPositions: (string | null)[];
}

interface UseTacticsUndoArgs {
  /** 执行重放写入（set_formation / set_slot_position / set_starting_xi），由调用方提供。 */
  replay: (snap: UndoSnapshot) => Promise<void>;
  /** 栈深上限，默认 20。 */
  maxDepth?: number;
}

/**
 * 阵容改动的撤销栈：写入前 push 当前快照，Ctrl+Z 弹出并 replay。
 * 重放期间 isReplaying 为 true，调用方据此锁住输入。
 */
export function useTacticsUndo({ replay, maxDepth = 20 }: UseTacticsUndoArgs) {
  const stack = useRef<UndoSnapshot[]>([]);
  const [canUndo, setCanUndo] = useState(false);
  const [isReplaying, setIsReplaying] = useState(false);

  const push = useCallback(
    (snap: UndoSnapshot) => {
      stack.current.push(snap);
      if (stack.current.length > maxDepth) stack.current.shift();
      setCanUndo(true);
    },
    [maxDepth],
  );

  const undo = useCallback(async () => {
    const snap = stack.current.pop();
    if (!snap) return;
    setCanUndo(stack.current.length > 0);
    setIsReplaying(true);
    try {
      await replay(snap);
    } finally {
      setIsReplaying(false);
    }
  }, [replay]);

  const clear = useCallback(() => {
    stack.current = [];
    setCanUndo(false);
  }, []);

  return { push, undo, canUndo, clear, isReplaying };
}
