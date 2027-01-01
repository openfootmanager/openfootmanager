// Generated from the game's rules.
export const MIN_LOAN_DAYS = 30;
export const MAX_LOAN_DAYS = 370;
export const MAX_CONTRACT_YEARS = 5;
export const ATTENTION_PRIORITIES = ["High", "Urgent"] as const;
export const WONDERKID_MAX_AGE = 20;
export const WONDERKID_POTENTIAL_TIER = "S";
export const WONDERKID_MIN_GROWTH_ROOM = 14;
export const TRAINING_DAYS = { Intense: [0, 1, 2, 3, 4, 5], Balanced: [0, 1, 3, 4], Light: [1, 3] };
export const REGULATION_SHOOTOUT_KICKS = 5;
export const MANAGER_NAME_MAX_LENGTH = 30;
export const MAX_TRAINING_GROUPS = 5;
export const MAX_ASSIGNMENTS_PER_SCOUT = 1;
export const TRAIT_REQUIREMENTS = {
  Speedster: [{"attribute":"pace","operator":">=","value":85}],
  Tank: [{"attribute":"strength","operator":">=","value":85},{"attribute":"stamina","operator":">=","value":75}],
  Agile: [{"attribute":"agility","operator":">=","value":85}],
  Tireless: [{"attribute":"stamina","operator":">=","value":90}],
  Playmaker: [{"attribute":"passing","operator":">=","value":80},{"attribute":"vision","operator":">=","value":80}],
  Sharpshooter: [{"attribute":"shooting","operator":">=","value":85}],
  Dribbler: [{"attribute":"dribbling","operator":">=","value":85}],
  BallWinner: [{"attribute":"tackling","operator":">=","value":80},{"attribute":"aggression","operator":">=","value":70}],
  Rock: [{"attribute":"defending","operator":">=","value":85},{"attribute":"positioning","operator":">=","value":75}],
  Leader: [{"attribute":"leadership","operator":">=","value":85},{"attribute":"teamwork","operator":">=","value":75}],
  CoolHead: [{"attribute":"composure","operator":">=","value":85},{"attribute":"decisions","operator":">=","value":80}],
  Visionary: [{"attribute":"vision","operator":">=","value":85}],
  HotHead: [{"attribute":"aggression","operator":">=","value":85},{"attribute":"composure","operator":"<","value":50}],
  TeamPlayer: [{"attribute":"teamwork","operator":">=","value":85}],
  SafeHands: [{"attribute":"handling","operator":">=","value":85}],
  CatReflexes: [{"attribute":"reflexes","operator":">=","value":85}],
  AerialDominance: [{"attribute":"aerial","operator":">=","value":85}],
  CompleteForward: [{"attribute":"shooting","operator":">=","value":75},{"attribute":"dribbling","operator":">=","value":75},{"attribute":"pace","operator":">=","value":70},{"attribute":"strength","operator":">=","value":70}],
  Engine: [{"attribute":"stamina","operator":">=","value":85},{"attribute":"pace","operator":">=","value":70},{"attribute":"teamwork","operator":">=","value":75}],
  SetPieceSpecialist: [{"attribute":"passing","operator":">=","value":80},{"attribute":"shooting","operator":">=","value":75},{"attribute":"vision","operator":">=","value":75}],
} as const;
