import { useCallback, useEffect, useRef, useState } from "react";

import {
  resolveDrop,
  type DragSource,
  type DropAction,
  type DropTarget,
  type ResolveCtx,
} from "./dragResolve";

export interface UseTacticsDragArgs {
  /** 点击与拖拽的位移阈值（像素），默认 4。 */
  thresholdPx?: number;
  /** 超阈值松手且命中落点时回调（已 resolveDrop 成 DropAction）。 */
  onDrop: (action: DropAction) => void;
  /** 未超阈值松手（= 点击）时回调。 */
  onSelect: (playerId: string) => void;
  /** 用指针坐标命中落点（槽位 / 替补区），命中不到返回 null（= 球场外）。 */
  hitTest: (clientX: number, clientY: number) => DropTarget | null;
  /** 判定所需的实时阵容事实。 */
  resolveCtx: ResolveCtx;
}

export interface UseTacticsDragResult {
  beginDrag: (source: DragSource, event: React.PointerEvent) => void;
  dragging: DragSource | null;
  ghost: { x: number; y: number } | null;
}

/**
 * Pointer 事件拖拽状态机：beginDrag 记录起点，位移超阈值才进入拖拽（渲染幽灵），
 * 未超阈值松手 = 点击（onSelect），超阈值松手 = 落点判定（onDrop）。
 */
export function useTacticsDrag({
  thresholdPx = 4,
  onDrop,
  onSelect,
  hitTest,
  resolveCtx,
}: UseTacticsDragArgs): UseTacticsDragResult {
  const [dragging, setDragging] = useState<DragSource | null>(null);
  const [ghost, setGhost] = useState<{ x: number; y: number } | null>(null);
  const start = useRef<{ x: number; y: number } | null>(null);
  const active = useRef<DragSource | null>(null);
  const pastThreshold = useRef(false);

  const beginDrag = useCallback((source: DragSource, event: React.PointerEvent) => {
    active.current = source;
    start.current = { x: event.clientX, y: event.clientY };
    pastThreshold.current = false;
    setDragging(source);
  }, []);

  useEffect(() => {
    if (!dragging) return;

    function onMove(e: PointerEvent) {
      if (!start.current) return;
      const dx = e.clientX - start.current.x;
      const dy = e.clientY - start.current.y;
      if (!pastThreshold.current && Math.hypot(dx, dy) > thresholdPx) {
        pastThreshold.current = true;
      }
      if (pastThreshold.current) setGhost({ x: e.clientX, y: e.clientY });
    }

    function onUp(e: PointerEvent) {
      const source = active.current;
      if (source && pastThreshold.current) {
        const target = hitTest(e.clientX, e.clientY) ?? { kind: "outside" as const };
        onDrop(resolveDrop(source, target, resolveCtx));
      } else if (source) {
        onSelect(source.playerId); // 未超阈值 = 点击
      }
      active.current = null;
      start.current = null;
      pastThreshold.current = false;
      setDragging(null);
      setGhost(null);
    }

    document.addEventListener("pointermove", onMove);
    document.addEventListener("pointerup", onUp);
    return () => {
      document.removeEventListener("pointermove", onMove);
      document.removeEventListener("pointerup", onUp);
    };
  }, [dragging, thresholdPx, hitTest, onDrop, onSelect, resolveCtx]);

  return { beginDrag, dragging, ghost };
}
