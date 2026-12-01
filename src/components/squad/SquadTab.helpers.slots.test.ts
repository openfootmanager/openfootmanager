import { describe, expect, it } from "vitest";

import type { PlayerData } from "../../store/gameStore";
import { cannedPositionTable } from "../../test-utils/positionTable";
import {
  buildAssignBestFitSlot,
  buildStartingXIIds,
  buildDemoteFromStartingXi,
  buildPitchRows,
  buildPromoteToStartingXi,
  buildRoleCoverageSummary,
  getDeployedPosition,
  type LineupPositions,
  slotPositionsOf,
} from "./SquadTab.helpers";

/** A player whose natural position is `position`; only what the helpers read is filled. */
const natural = (id: string, position: string): PlayerData =>
  ({
    id,
    full_name: id,
    match_name: id,
    position,
    natural_position: position,
    alternate_positions: [],
    condition: 100,
    injury: null,
    match_day_eligible: true,
    attributes: {},
  }) as unknown as PlayerData;

const FOUR_FOUR_TWO = [
  "Goalkeeper",
  "LeftBack",
  "CenterBack",
  "CenterBack",
  "RightBack",
  "LeftMidfielder",
  "CentralMidfielder",
  "CentralMidfielder",
  "RightMidfielder",
  "Striker",
  "Striker",
];

/** The backend's lineup for a 4-4-2 whose slot `index` the manager moved to `position`. */
const lineupWithSlotMoved = (
  index: number,
  position: string,
  formation = "4-4-2",
): LineupPositions => ({
  formation,
  slot_positions: FOUR_FOUR_TWO.map((own, slot) => (slot === index ? position : own)),
});

describe("the club's slots, from the backend's lineup", () => {
  /**
   * Given no lineup yet, a lineup for another formation (the manager just changed shape), and a
   *       lineup for this one with a slot moved
   * When the slots are read
   * Then the first two are the formation's own, as the screens showed them before the lineup
   *      loaded, and the last is the club's, the moved slot included.
   */
  it("falls back to the formation's own until the lineup for this formation has answered", () => {
    const moved = lineupWithSlotMoved(6, "DefensiveMidfielder");

    expect(slotPositionsOf("4-4-2", null)).toEqual(FOUR_FOUR_TWO);
    expect(slotPositionsOf("4-4-2", undefined)).toEqual(FOUR_FOUR_TWO);
    expect(
      slotPositionsOf("4-4-2", lineupWithSlotMoved(6, "DefensiveMidfielder", "4-3-3")),
    ).toEqual(FOUR_FOUR_TWO);
    expect(slotPositionsOf("4-4-2", moved)[6]).toBe("DefensiveMidfielder");
    expect(slotPositionsOf("4-4-2", moved)).toHaveLength(11);
  });

  /**
   * Given a club of nine players in a 4-4-2 (the backend's lineup lists all eleven slots' positions,
   *       the vacant ones included), the vacant tenth slot moved to left winger and, in another case,
   *       the filled seventh moved to defensive midfield
   * When the slots are read
   * Then they are the club's eleven, the vacant slot at left winger (not the formation's striker)
   *      and the moved one at defensive midfield.
   */
  it("shows where a vacant slot was moved, and keeps the formation's length", () => {
    const vacantMoved: LineupPositions = {
      formation: "4-4-2",
      slot_positions: FOUR_FOUR_TWO.map((own, slot) => (slot === 9 ? "LeftWinger" : own)),
    };
    const filledMoved = lineupWithSlotMoved(6, "DefensiveMidfielder");

    expect(slotPositionsOf("4-4-2", vacantMoved)).toHaveLength(11);
    expect(slotPositionsOf("4-4-2", vacantMoved)[9]).toBe("LeftWinger");
    expect(slotPositionsOf("4-4-2", vacantMoved)[10]).toBe("Striker");
    expect(slotPositionsOf("4-4-2", filledMoved)[6]).toBe("DefensiveMidfielder");
  });

  /**
   * Given a lineup that lists fewer slot positions than the formation has (a stale or partial
   *       answer)
   * When the slots are read
   * Then the formation's own fill the rest, so the length stays the formation's.
   */
  it("fills a missing slot position from the formation", () => {
    const partial: LineupPositions = { formation: "4-4-2", slot_positions: ["Goalkeeper"] };

    expect(slotPositionsOf("4-4-2", partial)).toEqual(FOUR_FOUR_TWO);
  });

  /**
   * Given a 4-4-2 lineup with a centre-midfield slot moved to defensive midfield
   * When the pitch's rows are built
   * Then the lines are the formation's (labels and heights unchanged), and the moved slot is named
   *      by its new position.
   */
  it("names a moved slot on the pitch and keeps the lines", () => {
    const plain = buildPitchRows("4-4-2");
    const moved = buildPitchRows("4-4-2", lineupWithSlotMoved(6, "DefensiveMidfielder"));

    expect(moved.map((row) => [row.label, row.y])).toEqual(plain.map((row) => [row.label, row.y]));
    expect(moved.flatMap((row) => row.positions)[6]).toBe("DefensiveMidfielder");
    expect(plain.flatMap((row) => row.positions)[6]).toBe("CentralMidfielder");
  });

  /**
   * Given a starter in the moved slot
   * When the position he is deployed in is read for the profile's role picker
   * Then it is the moved slot's position with the lineup, and the formation's without one.
   */
  it("reads the deployed position from the moved slot", () => {
    const team = { formation: "4-4-2", starting_xi_ids: FOUR_FOUR_TWO.map((_, i) => `p${i}`) };

    expect(getDeployedPosition(team, "p6")).toBe("CentralMidfielder");
    expect(getDeployedPosition(team, "p6", lineupWithSlotMoved(6, "DefensiveMidfielder"))).toBe(
      "DefensiveMidfielder",
    );
    expect(getDeployedPosition(team, "bench")).toBeNull();
  });

  /**
   * Given a squad that needs cover by role, and a lineup with both centre-midfield slots moved to
   *       defensive midfield
   * When the role coverage is summed
   * Then the club needs two defensive midfielders and no centre midfielders.
   */
  it("counts the roles the club's slots need", () => {
    const players = FOUR_FOUR_TWO.map((position, index) => natural(`p${index}`, position));
    const ids = players.map((player) => player.id);
    const moved: LineupPositions = {
      formation: "4-4-2",
      slot_positions: FOUR_FOUR_TWO.map((own, slot) =>
        slot === 6 || slot === 7 ? "DefensiveMidfielder" : own,
      ),
    };

    const required = (lineup?: LineupPositions) =>
      Object.fromEntries(
        buildRoleCoverageSummary(
          players,
          ids,
          "4-4-2",
          cannedPositionTable(),
          undefined,
          lineup,
        ).map((coverage) => [coverage.role, coverage.requiredSlots]),
      );

    expect(required().CentralMidfielder).toBe(2);
    expect(required(moved).DefensiveMidfielder).toBe(2);
    expect(required(moved).CentralMidfielder).toBeUndefined();
  });

  /**
   * Given a natural defensive midfielder in the eleven, and slot 8 (right midfield) moved to
   *       defensive midfield
   * When he is sent to the slot that fits him best
   * Then he goes to the moved slot (his own position, the only exact fit); without the lineup every
   *      midfield slot is only a position he can play, and the first of them (slot 5) is taken.
   */
  it("sends a player to the moved slot that suits him", () => {
    const positions = [...FOUR_FOUR_TWO];
    positions[10] = "DefensiveMidfielder";
    const players = positions.map((position, index) => natural(`p${index}`, position));
    const byId = new Map(players.map((player) => [player.id, player]));
    const ids = players.map((player) => player.id);

    const without = buildAssignBestFitSlot(ids, byId, "4-4-2", "p10", cannedPositionTable());
    const withMove = buildAssignBestFitSlot(
      ids,
      byId,
      "4-4-2",
      "p10",
      cannedPositionTable(),
      undefined,
      lineupWithSlotMoved(8, "DefensiveMidfielder"),
    );

    expect(without?.[5]).toBe("p10");
    expect(withMove?.[8]).toBe("p10");
  });
  /**
   * Given a natural right midfielder in slot 8, a natural right midfielder and a natural defensive
   *       midfielder on the bench, and slot 8 moved to defensive midfield
   * When the starter is sent to the bench
   * Then the bench player who fits the moved slot comes on (the defensive midfielder); without the
   *      lineup it is the right midfielder.
   */
  it("brings on the bench player who suits the moved slot", () => {
    const starters = FOUR_FOUR_TWO.map((position, index) => natural(`p${index}`, position));
    const bench = [natural("b_rm", "RightMidfielder"), natural("b_dm", "DefensiveMidfielder")];
    const ids = starters.map((player) => player.id);

    const without = buildDemoteFromStartingXi(
      ids,
      [...starters, ...bench],
      "4-4-2",
      "p8",
      cannedPositionTable(),
    );
    const withMove = buildDemoteFromStartingXi(
      ids,
      [...starters, ...bench],
      "4-4-2",
      "p8",
      cannedPositionTable(),
      undefined,
      lineupWithSlotMoved(8, "DefensiveMidfielder"),
    );

    expect(without?.[8]).toBe("b_rm");
    expect(withMove?.[8]).toBe("b_dm");
  });

  /**
   * Given fewer than eight saved starters (the eleven is rebuilt), a squad of eleven natural
   *       starters and a spare natural defensive midfielder, slot 6 moved to defensive midfield,
   *       and the backend's lineup naming the eleven it fields (the centre midfielder stays)
   * When the eleven is built for the screen
   * Then it is the backend's eleven, not a second pick of ours (which, from the same moved slots
   *      alone, puts the spare defensive midfielder in the moved slot).
   */
  it("shows the eleven the backend fields when it has answered, whoever the local pick prefers", () => {
    const starters = FOUR_FOUR_TWO.map((position, index) => natural(`p${index}`, position));
    const spare = natural("spare_dm", "DefensiveMidfielder");
    const players = [...starters, spare];
    const fielded = starters.map((player) => player.id);
    const slotsOnly = lineupWithSlotMoved(6, "DefensiveMidfielder");
    const lineup: LineupPositions = {
      ...slotsOnly,
      eleven: fielded.map((player_id) => ({ player_id })),
    };

    const localPick = buildStartingXIIds(
      players,
      [],
      "4-4-2",
      cannedPositionTable(),
      undefined,
      slotsOnly,
    );
    const withLineup = buildStartingXIIds(
      players,
      [],
      "4-4-2",
      cannedPositionTable(),
      undefined,
      lineup,
    );

    expect(localPick[6]).toBe("spare_dm");
    expect(withLineup).toEqual(fielded);
  });

  /**
   * Given a natural defensive midfielder on the bench, and slot 8 moved to defensive midfield
   * When he is promoted into the eleven
   * Then he takes the moved slot, the only one he fits exactly; without the lineup he is not put
   *      there.
   */
  it("promotes a player into the moved slot that suits him", () => {
    const starters = FOUR_FOUR_TWO.map((position, index) => natural(`p${index}`, position));
    const bench = natural("b_dm", "DefensiveMidfielder");
    const byId = new Map([...starters, bench].map((player) => [player.id, player]));
    const ids = starters.map((player) => player.id);

    const without = buildPromoteToStartingXi(ids, byId, "4-4-2", "b_dm", cannedPositionTable());
    const withMove = buildPromoteToStartingXi(
      ids,
      byId,
      "4-4-2",
      "b_dm",
      cannedPositionTable(),
      undefined,
      lineupWithSlotMoved(8, "DefensiveMidfielder"),
    );

    expect(without?.[8]).not.toBe("b_dm");
    expect(withMove?.[8]).toBe("b_dm");
  });
});
