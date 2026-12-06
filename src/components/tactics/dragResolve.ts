/** 拖拽源：球场上的首发，或右侧列表里的替补/后备。 */
export type DragSource =
  | { kind: "starter"; playerId: string; fromSlot: number }
  | { kind: "bench"; playerId: string };

/** 落点：某槽位、替补区、或球场外。 */
export type DropTarget =
  | { kind: "slot"; slotIndex: number }
  | { kind: "bench" }
  | { kind: "outside" };

/** 落点判定结果：换人 / 顶替(含移动到空槽) / 撤下 / 无操作。 */
export type DropAction =
  | { type: "swap"; a: number; b: number }
  | { type: "promote"; playerId: string; toSlot: number }
  | { type: "demote"; playerId: string }
  | { type: "none" };

/** 判定所需的实时阵容事实，由调用方用当前 pitchSlots/playersById 构造。 */
export interface ResolveCtx {
  slotOccupant: (slotIndex: number) => string | null;
  isGoalkeeperSlot: (slotIndex: number) => boolean;
  isGoalkeeper: (playerId: string) => boolean;
  isEligible: (playerId: string) => boolean;
}

/**
 * 纯函数：把"拖谁 + 落到哪"判定成一个 DropAction。
 * 合法性（门将槽、资格）在此拦截，非法返回 none（不发起写入）。
 */
export function resolveDrop(source: DragSource, target: DropTarget, ctx: ResolveCtx): DropAction {
  if (target.kind === "outside") return { type: "none" };

  if (target.kind === "bench") {
    if (source.kind === "starter") return { type: "demote", playerId: source.playerId };
    return { type: "none" }; // 拖替补到替补区 = 无操作
  }

  // target.kind === "slot"
  const { slotIndex } = target;
  if (ctx.isGoalkeeperSlot(slotIndex) && !ctx.isGoalkeeper(source.playerId)) {
    return { type: "none" }; // 门将槽只收门将
  }
  if (!ctx.isEligible(source.playerId)) return { type: "none" };

  if (source.kind === "bench") {
    return { type: "promote", playerId: source.playerId, toSlot: slotIndex };
  }

  // starter → slot
  if (slotIndex === source.fromSlot) return { type: "none" }; // 拖回原槽
  const occupant = ctx.slotOccupant(slotIndex);
  if (occupant) return { type: "swap", a: source.fromSlot, b: slotIndex };
  return { type: "promote", playerId: source.playerId, toSlot: slotIndex }; // 空槽 = 移动
}
