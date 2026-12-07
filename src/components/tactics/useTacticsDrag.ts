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
  /** 拖拽中指针正悬停的落点，供高亮落点；未拖拽或悬停在球场外为 null。 */
  hoverTarget: DropTarget | null;
}

/**
 * Pointer 事件拖拽状态机：beginDrag 记录起点，位移超阈值才进入拖拽（渲染幽灵），
 * 未超阈值松手 = 点击（onSelect），超阈值松手 = 落点判定（onDrop）。
 *
 * 拖拽结束后浏览器会在指针下的元素上合成一个 click；它必须被吞掉，否则一次拖拽
 * 会顺手"选中"指针下的球员或按钮。吞掉靠一个常驻的捕获阶段监听 + 标志位：
 * 标志只在"真实拖拽的 pointerup 之后、下一次 pointerdown 之前"为真。
 *
 * pointerdown 必须 preventDefault：否则浏览器从这个指针启动原生文本选择，
 * 按住拖拽时会"选中"指针划过的一切文字。拖拽进行期间（从按下起）body 带
 * tactics-dragging 类，App.css 里不受层管辖的规则让整页显示抓握手光标，
 * 盖过 token 和替补项自己的 cursor-grab。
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
  const [hoverTarget, setHoverTarget] = useState<DropTarget | null>(null);
  const start = useRef<{ x: number; y: number } | null>(null);
  const active = useRef<DragSource | null>(null);
  const pastThreshold = useRef(false);
  const suppressClick = useRef(false);

  const beginDrag = useCallback((source: DragSource, event: React.PointerEvent) => {
    // 取消这个指针的浏览器默认行为，原生文本选择/拖拽就此不会启动。
    event.preventDefault();
    active.current = source;
    start.current = { x: event.clientX, y: event.clientY };
    pastThreshold.current = false;
    // 任何新交互都先清掉上一轮拖拽可能残留的吞 click 标志。
    suppressClick.current = false;
    setDragging(source);
  }, []);

  // 常驻监听：合成 click 在拖拽的 pointerup 之后、React 提交 dragging=null 之前派发，
  // 不能挂在随 dragging 生灭的 effect 里。
  useEffect(() => {
    function onClickCapture(e: MouseEvent) {
      if (!suppressClick.current) return;
      suppressClick.current = false;
      e.preventDefault();
      e.stopPropagation();
    }
    function onPointerDown() {
      suppressClick.current = false;
    }
    document.addEventListener("click", onClickCapture, true);
    document.addEventListener("pointerdown", onPointerDown);
    return () => {
      document.removeEventListener("click", onClickCapture, true);
      document.removeEventListener("pointerdown", onPointerDown);
    };
  }, []);

  // 拖拽期间整页显示抓握手：body 类 + App.css 的规则（见文档注释）。
  useEffect(() => {
    if (!dragging) return;
    document.body.classList.add("tactics-dragging");
    return () => document.body.classList.remove("tactics-dragging");
  }, [dragging]);

  useEffect(() => {
    if (!dragging) return;

    function onMove(e: PointerEvent) {
      if (!start.current) return;
      const dx = e.clientX - start.current.x;
      const dy = e.clientY - start.current.y;
      if (!pastThreshold.current && Math.hypot(dx, dy) > thresholdPx) {
        pastThreshold.current = true;
      }
      if (pastThreshold.current) {
        setGhost({ x: e.clientX, y: e.clientY });
        setHoverTarget(hitTest(e.clientX, e.clientY));
      }
    }

    function onUp(e: PointerEvent) {
      const source = active.current;
      if (source && pastThreshold.current) {
        suppressClick.current = true;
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
      setHoverTarget(null);
    }

    document.addEventListener("pointermove", onMove);
    document.addEventListener("pointerup", onUp);
    return () => {
      document.removeEventListener("pointermove", onMove);
      document.removeEventListener("pointerup", onUp);
    };
  }, [dragging, thresholdPx, hitTest, onDrop, onSelect, resolveCtx]);

  return { beginDrag, dragging, ghost, hoverTarget };
}
