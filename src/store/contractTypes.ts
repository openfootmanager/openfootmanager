// A player's contracts and moves between clubs, as the backend sends them.

export type PlayerMovementKind =
  | "permanent_transfer"
  | "loan_start"
  | "loan_return"
  | "loan_to_buy"
  | "free_agent_signing"
  | "released"
  | "renewal"
  | "retired"
  | "initial_contract";

/** How a contract came to exist. Mirrors `ContractSource` in the domain crate. */
export type ContractSource = "initial" | "legacy_migrated" | "renewal" | "free_agent" | "transfer";

export type ReleaseReason = "expired" | "terminated";

/** The terms of one agreement, carried by a ledger entry that makes a contract. */
export interface ContractRecord {
  /** `null` is an honest unknown (a save from before starts were recorded). */
  start?: string | null;
  end?: string | null;
  /** Omitted when the reader cannot see the agreement's pay. */
  weekly_wage?: number;
  source: ContractSource;
}

export interface PlayerMovementEntry {
  date: string;
  kind: PlayerMovementKind;
  from_team_id?: string | null;
  from_team_name?: string | null;
  to_team_id?: string | null;
  to_team_name?: string | null;
  fee?: number | null;
  loan_end_date?: string | null;
  contract?: ContractRecord | null;
  release_reason?: ReleaseReason | null;
}

export interface ContractExitIntentData {
  kind: "let_expire";
  set_on: string;
  reason?: string | null;
}

export interface ContractRenewalStateData {
  // Backend `RenewalSessionStatus` (domain/player.rs) uses serde default enum
  // representation — PascalCase variant names on the wire. Do not confuse with
  // the lowercase `session_status` in command responses, which goes through a
  // dedicated `serialize_session_status()` helper on the Rust side.
  status: "Idle" | "Open" | "Agreed" | "Blocked" | "Stalled";
  manager_blocked_until?: string | null;
  last_attempt_date?: string | null;
  last_assistant_attempt_date?: string | null;
  last_outcome?: string | null;
  conversation_round: number;
  exit_intent?: ContractExitIntentData | null;
}
