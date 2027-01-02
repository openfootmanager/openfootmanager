// Generated from the package wire types.
export const PLAY_STYLES = ["Balanced", "Attacking", "Defensive", "Possession", "Counter", "HighPress"] as const;
export const POSITIONS = ["Goalkeeper", "Defender", "Midfielder", "Forward", "RightBack", "CenterBack", "LeftBack", "RightWingBack", "LeftWingBack", "DefensiveMidfielder", "CentralMidfielder", "AttackingMidfielder", "RightMidfielder", "LeftMidfielder", "RightWinger", "LeftWinger", "Striker"] as const;
export const COMPETITION_TYPES = ["League", "Cup", "ContinentalClub", "InternationalClub", "InternationalNation", "FriendlyCup"] as const;
export const COMPETITION_SCOPES = ["Domestic", "Regional", "Continental", "International"] as const;
export const COMPETITION_FORMATS = ["LeagueTable", "Knockout", "GroupAndKnockout"] as const;
export const SELECTOR_KINDS = ["topByReputation", "allInCountry", "allInRegion", "championsOf"] as const;
export const STAFF_ROLES = ["AssistantManager", "Coach", "Scout", "Physio"] as const;
export const COACHING_SPECIALIZATIONS = ["Fitness", "Technique", "Tactics", "Defending", "Attacking", "GoalKeeping", "Youth"] as const;
export const KIT_PATTERNS = ["Solid", "Stripes", "Hoops", "HalfAndHalf", "Diagonal"] as const;
export const FOOT_OPTIONS = ["Left", "Right", "Both"] as const;
export const PACKAGE_TYPES = ["database", "patch", "assets"] as const;
export const SELECTOR_KIND_FIELDS = {
  topByReputation: ["country", "count", "excludeCompetitions"],
  allInCountry: ["country", "excludeCompetitions"],
  allInRegion: ["region", "excludeCompetitions"],
  championsOf: ["sourceCompetition", "count"],
} as const;
export const FALLBACK_LEAGUE_LEGS = [1, 2] as const;
export const WIRE_MAX = { u8: 255, u32: 4294967295, safe: 9007199254740991 } as const;
export const RATING_MIN = 1;
export const RATING_MAX = 99;
export const REPUTATION_MIN = 0;
export const REPUTATION_MAX = 1000;
export const TEAM_COLOR = /^#[0123456789abcdefABCDEF]{6}$/;
