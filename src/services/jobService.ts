import { invoke } from "@tauri-apps/api/core";
import type { GameStateData } from "../store/gameStore";
import type { JobApplicationResponse as GeneratedJobApplicationResponse } from "../store/generated/JobApplicationResponse";
import { invokeForCareer } from "./careerInvoke";

export interface JobOpportunity {
  team_id: string;
  team_name: string;
  city: string;
  reputation: number;
  last_league_position: number | null;
}

export type JobApplicationResponse = Omit<GeneratedJobApplicationResponse, "game"> & {
  game: GameStateData;
};

export async function getAvailableJobs(): Promise<JobOpportunity[]> {
  return invoke<JobOpportunity[]>("get_available_jobs");
}

export async function applyForJob(teamId: string): Promise<JobApplicationResponse> {
  return invokeForCareer<JobApplicationResponse>("apply_for_job", { teamId });
}
