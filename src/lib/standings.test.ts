import { describe, expect, it } from "vitest";
import { sortedStandings } from "./standings";

function standing(points: number, goalsFor: number, goalsAgainst: number) {
  return { points, goals_for: goalsFor, goals_against: goalsAgainst };
}

describe("sortedStandings", () => {
  /** Given a higher-scoring runner-up, when ranked, then the points leader still wins. */
  it("ranks on points first", () => {
    const leader = standing(10, 0, 0);
    const second = standing(9, 99, 0);
    expect(sortedStandings([second, leader])).toEqual([leader, second]);
  });

  /** Given equal points, when ranked, then +7 beats +5 despite scoring fewer goals. */
  it("breaks equal points on goal difference", () => {
    const leader = standing(10, 8, 1);
    const second = standing(10, 20, 15);
    expect(sortedStandings([second, leader])).toEqual([leader, second]);
  });

  /** Given two clubs on +5, when ranked in either input order, then the higher scorer leads. */
  it("breaks equal points and goal difference on goals scored", () => {
    const leader = standing(10, 20, 15);
    const second = standing(10, 6, 1);
    expect(sortedStandings([second, leader])).toEqual([leader, second]);
    expect(sortedStandings([leader, second])).toEqual([leader, second]);
  });

  /** Given an unordered table, when ranked, then the original stays in store order. */
  it("sorts a table best-first without moving the original rows", () => {
    const table = [standing(3, 1, 1), standing(9, 10, 2), standing(3, 5, 5), standing(6, 4, 4)];
    const original = [...table];
    expect(sortedStandings(table)).toEqual([original[1], original[3], original[2], original[0]]);
    expect(table).toEqual(original);
  });

  /** Given an exact tie, when ranked, then a fresh array keeps the incoming order. */
  it("returns a new array even when the clubs are tied", () => {
    const beta = { team_id: "beta", ...standing(4, 2, 2) };
    const alpha = { team_id: "alpha", ...standing(4, 2, 2) };
    const table = [beta, alpha];
    const ranked = sortedStandings(table);
    expect(ranked).not.toBe(table);
    expect(ranked).toEqual([beta, alpha]);
  });
});
