// The package format is the Rust `*Def` structs, and these are generated from them. Only what the
// editor alone uses is written here.
import type { CompetitionDefinition } from "./generated/CompetitionDefinition";
import type { ConfederationDef } from "./generated/ConfederationDef";
import type { CountryDef } from "./generated/CountryDef";
import type { NamesDefinition } from "./generated/NamesDefinition";
import type { PlayerDef } from "./generated/PlayerDef";
import type { StaffDef } from "./generated/StaffDef";
import type { TeamDef } from "./generated/TeamDef";
import type { WorldMetaDef } from "./generated/WorldMetaDef";

export type { CompetitionDefinition as CompetitionDef } from "./generated/CompetitionDefinition";
export type { CompetitionFormat } from "./generated/CompetitionFormat";
export type { CompetitionScope } from "./generated/CompetitionScope";
export type { CompetitionType } from "./generated/CompetitionType";
export type { ConfederationDef } from "./generated/ConfederationDef";
export type { CountryDef } from "./generated/CountryDef";
export type { FallbackLeagueConfig } from "./generated/FallbackLeagueConfig";
export type { Footedness } from "./generated/Footedness";
export type { KitPattern } from "./generated/KitPattern";
export type { NamePool } from "./generated/NamePool";
export type { NamesDefinition } from "./generated/NamesDefinition";
export type { PackageIssue } from "./generated/PackageIssue";
export type { PackageProjectData } from "./generated/PackageProjectData";
export type { ParticipantSpec } from "./generated/ParticipantSpec";
export type { PlayerAttributes as PlayerAttributesDef } from "./generated/PlayerAttributes";
export type { PlayerCareerEntryDef } from "./generated/PlayerCareerEntryDef";
export type { PlayerDef } from "./generated/PlayerDef";
export type { Position } from "./generated/Position";
export type { SelectorKind } from "./generated/SelectorKind";
export type { SelectorSpec } from "./generated/SelectorSpec";
export type { StaffDef } from "./generated/StaffDef";
export type { TeamColorsDef } from "./generated/TeamColorsDef";
export type { TeamDef } from "./generated/TeamDef";
export type { WorldMetaDef } from "./generated/WorldMetaDef";

export type EditTab =
  | "metadata"
  | "confederations"
  | "countries"
  | "teams"
  | "players"
  | "youth"
  | "staff"
  | "names"
  | "competitions";

/**
 * The eight collections of a package project, as the editor holds them and as a save names them.
 * Here, beside the entity types, so the service that saves a project and the editor that plans the
 * save share one definition instead of the service trusting a type parameter.
 */
export interface PackageCollections {
  meta: WorldMetaDef;
  confederations: ConfederationDef[];
  countries: CountryDef[];
  teams: TeamDef[];
  players: PlayerDef[];
  staff: StaffDef[];
  names: NamesDefinition;
  competitions: CompetitionDefinition[];
}
export interface RecentProject {
  path: string;
  name: string;
  openedAt: string;
  lastValidation?: { errors: number; warnings: number; checkedAt: string };
}
