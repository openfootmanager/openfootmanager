import type { ManagerCareerStats } from "../store/types";

export function careerWinRate({
  wins,
  matches_managed,
}: Pick<ManagerCareerStats, "wins" | "matches_managed">): string {
  return formatWinRate(matches_managed > 0 ? (wins / matches_managed) * 100 : null);
}

export function formatWinRate(
  rate: number | string | null | undefined,
  style: "percent" | "whole" | "decimal" = "percent",
): string {
  if (rate == null || rate === "") return "\u2014";
  if (typeof rate === "string") return `${rate}%`;
  if (style === "decimal") return rate.toFixed(2);
  return `${Math.round(rate)}${style === "percent" ? "%" : ""}`;
}
