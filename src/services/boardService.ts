import { invoke } from "@tauri-apps/api/core";

import type { BoardExpectationView } from "../store/generated/BoardExpectationView";

/**
 * What the board expects of the user's league season and where the user stands against it
 * (`ofm_core::board_view`): the target, the place and points as the board counts them, and the
 * off-course guard's own reading. Null when the board has set the user no mandate.
 */
export async function getBoardExpectation(): Promise<BoardExpectationView | null> {
  return invoke<BoardExpectationView | null>("get_board_expectation");
}
