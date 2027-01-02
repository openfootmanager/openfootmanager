import { invoke } from "@tauri-apps/api/core";

import type { PackageCollections, WorldMetaDef } from "../store/packageEditorTypes";
import type { WorldsLibrary } from "../store/generated/WorldsLibrary";

export type NewWorldInput = Pick<
  WorldMetaDef,
  "id" | "name" | "description" | "author" | "defaultFollowedCompetitions"
>;

export function createWorldProject(meta: NewWorldInput): Promise<string> {
  return invoke<string>("create_world_project", { slug: meta.id, meta });
}

export type CompetitionField = Pick<
  PackageCollections,
  "teams" | "countries" | "confederations" | "competitions"
> &
  Pick<WorldMetaDef, "packageType">;

export function previewParticipantCount(
  field: CompetitionField,
  draft: CompetitionField["competitions"][number],
  editingIndex: number | null,
): Promise<number | null> {
  const competitions = [...field.competitions];
  competitions[editingIndex ?? competitions.length] = draft;
  return invoke<number | null>("preview_participant_count", {
    ...field,
    competitions,
    id: draft.id,
  });
}

export function defaultArchiveName(id: string): Promise<string> {
  return invoke<string>("default_archive_name", { id });
}

export function exportPackageCsv(
  records: Pick<PackageCollections, "teams"> | Pick<PackageCollections, "players">,
  output: string,
): Promise<void> {
  const command = "teams" in records ? "export_teams_csv" : "export_players_csv";
  return invoke<void>(command, { ...records, output });
}

export function suggestPackageId(name: string): Promise<string> {
  return invoke<string>("suggest_package_id", { name });
}

export function getWorldsLibrary(paths: string[]): Promise<WorldsLibrary> {
  return invoke<WorldsLibrary>("get_worlds_library", { paths });
}

/** One finding about a package project. Mirrors the backend's `PackageIssue`. */
export interface PackageDiagnostic {
  code: string;
  file: string;
  params: Record<string, string>;
}

/** What validating a project reports: its issues and warnings, never its entities. */
export interface PackageDiagnostics {
  issues: PackageDiagnostic[];
  warnings: PackageDiagnostic[];
}

/**
 * Validate the project on disk. The backend reads the folder again, so save first; the answer is the
 * diagnostics alone, because the editor already holds every entity and re-sending them is what made
 * Validate slow on a large package.
 */
export async function validatePackageProject(dir: string): Promise<PackageDiagnostics> {
  const result = await invoke<PackageDiagnostics>("validate_package_project", { dir });
  return { ...result, warnings: result.warnings ?? [] };
}

/**
 * What a save sends. A collection left out is untouched on disk; one sent as an empty list is written
 * empty, so a caller never fills a missing collection with `[]`. Typed against the package's real
 * collection types, with no type parameter to name some other shape.
 */
export interface SavePackageRequest {
  dir: string;
  collections: Partial<PackageCollections>;
}

/** The collections a save wrote: only these may be marked clean. */
export interface SavePackageReceipt {
  saved: string[];
  filesWritten: number;
}

/** Save the collections of the open project that were sent; see [`SavePackageRequest`]. */
export function savePackageProject(request: SavePackageRequest): Promise<SavePackageReceipt> {
  return invoke<SavePackageReceipt>("save_package_project", {
    request: { dir: request.dir, ...request.collections },
  });
}
