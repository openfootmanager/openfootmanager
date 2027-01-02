import { invoke } from "@tauri-apps/api/core";

import type { BoardExpectationView } from "../store/generated/BoardExpectationView";
import type { BoardPreview } from "../store/generated/BoardPreview";

/**
 * What the board expects of the user's league season and where the user stands against it
 * (`ofm_core::board_view`): the target, the place and points as the board counts them, and the
 * off-course guard's own reading. Null when the board has set the user no mandate.
 */
export async function getBoardExpectation(): Promise<BoardExpectationView | null> {
  return invoke<BoardExpectationView | null>("get_board_expectation");
}

/**
 * What the board of `teamId` would ask of the user if they took the job there today
 * (`ofm_core::board_preview`): exactly what `getBoardExpectation` answers once they have. Null when
 * the job can't be taken or that board would set no target.
 */
export async function getJobBoardPreview(teamId: string): Promise<BoardPreview | null> {
  return invoke<BoardPreview | null>("get_job_board_preview", { teamId });
}

/**
 * The same of the board of `teamId` if the career began there: null when it can't begin there or
 * that board would set no target.
 */
export async function getCareerStartBoardPreview(teamId: string): Promise<BoardPreview | null> {
  return invoke<BoardPreview | null>("get_career_start_board_preview", { teamId });
}
