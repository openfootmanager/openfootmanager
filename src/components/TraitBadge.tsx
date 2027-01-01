import {
  Brain,
  Cat,
  CircleDot,
  Cog,
  Crown,
  Crosshair,
  Dumbbell,
  Eye,
  Flame,
  Hand,
  Heart,
  Mountain,
  Rocket,
  Shield,
  Sparkles,
  Star,
  Target,
  Users,
  Wind,
  Zap,
} from "lucide-react";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import {
  WONDERKID_MAX_AGE,
  WONDERKID_MIN_GROWTH_ROOM,
  WONDERKID_POTENTIAL_TIER,
} from "../store/generated/GameRules";
import type { PlayerTier } from "../store/generated/PlayerTier";

type TraitCategory = "physical" | "technical" | "mental" | "goalkeeper" | "special";

interface TraitMeta {
  icon: ReactNode;
  color: string;
  category: TraitCategory;
  requirements: TraitRequirement[];
}

type Translate = (key: string, params?: Record<string, string>) => string;

type TraitRequirement =
  | {
      labelKey: string;
      value: number;
      operator: ">=" | "<" | "<=";
    }
  /** The game names a player's potential by its tier, never by a number. */
  | { potentialTier: PlayerTier };

const TRAIT_META: Record<string, TraitMeta> = {
  Speedster: {
    icon: <Zap className="w-3 h-3" />,
    color: "text-cyan-400 bg-cyan-500/10 ring-cyan-500/30",
    category: "physical",
    requirements: [{ labelKey: "common.attributes.pace", value: 85, operator: ">=" }],
  },
  Tank: {
    icon: <Dumbbell className="w-3 h-3" />,
    color: "text-orange-400 bg-orange-500/10 ring-orange-500/30",
    category: "physical",
    requirements: [
      { labelKey: "common.attributes.strength", value: 85, operator: ">=" },
      { labelKey: "common.attributes.stamina", value: 75, operator: ">=" },
    ],
  },
  Agile: {
    icon: <Wind className="w-3 h-3" />,
    color: "text-fg bg-teal-500/10 ring-teal-500/30",
    category: "physical",
    requirements: [{ labelKey: "common.attributes.agility", value: 85, operator: ">=" }],
  },
  Tireless: {
    icon: <Heart className="w-3 h-3" />,
    color: "text-fg bg-green-500/10 ring-green-500/30",
    category: "physical",
    requirements: [{ labelKey: "common.attributes.stamina", value: 90, operator: ">=" }],
  },
  Playmaker: {
    icon: <Eye className="w-3 h-3" />,
    color: "text-purple-400 bg-purple-500/10 ring-purple-500/30",
    category: "technical",
    requirements: [
      { labelKey: "common.attributes.passing", value: 80, operator: ">=" },
      { labelKey: "common.attributes.vision", value: 80, operator: ">=" },
    ],
  },
  Sharpshooter: {
    icon: <Target className="w-3 h-3" />,
    color: "text-red-400 bg-red-500/10 ring-red-500/30",
    category: "technical",
    requirements: [{ labelKey: "common.attributes.shooting", value: 85, operator: ">=" }],
  },
  Dribbler: {
    icon: <Sparkles className="w-3 h-3" />,
    color: "text-yellow-400 bg-yellow-500/10 ring-yellow-500/30",
    category: "technical",
    requirements: [{ labelKey: "common.attributes.dribbling", value: 85, operator: ">=" }],
  },
  BallWinner: {
    icon: <Crosshair className="w-3 h-3" />,
    color: "text-amber-400 bg-amber-500/10 ring-amber-500/30",
    category: "technical",
    requirements: [
      { labelKey: "common.attributes.tackling", value: 80, operator: ">=" },
      { labelKey: "common.attributes.aggression", value: 70, operator: ">=" },
    ],
  },
  Rock: {
    icon: <Shield className="w-3 h-3" />,
    color: "text-slate-400 bg-slate-500/10 ring-slate-500/30",
    category: "technical",
    requirements: [
      { labelKey: "common.attributes.defending", value: 85, operator: ">=" },
      { labelKey: "common.attributes.positioning", value: 75, operator: ">=" },
    ],
  },
  Leader: {
    icon: <Crown className="w-3 h-3" />,
    color: "text-accent-400 bg-accent-500/10 ring-accent-500/30",
    category: "mental",
    requirements: [
      { labelKey: "common.attributes.leadership", value: 85, operator: ">=" },
      { labelKey: "common.attributes.teamwork", value: 75, operator: ">=" },
    ],
  },
  CoolHead: {
    icon: <Brain className="w-3 h-3" />,
    color: "text-blue-400 bg-blue-500/10 ring-blue-500/30",
    category: "mental",
    requirements: [
      { labelKey: "common.attributes.composure", value: 85, operator: ">=" },
      { labelKey: "common.attributes.decisions", value: 80, operator: ">=" },
    ],
  },
  Visionary: {
    icon: <Eye className="w-3 h-3" />,
    color: "text-fg bg-indigo-500/10 ring-indigo-500/30",
    category: "mental",
    requirements: [{ labelKey: "common.attributes.vision", value: 85, operator: ">=" }],
  },
  HotHead: {
    icon: <Flame className="w-3 h-3" />,
    color: "text-red-500 bg-red-500/10 ring-red-500/30",
    category: "mental",
    requirements: [
      { labelKey: "common.attributes.aggression", value: 85, operator: ">=" },
      { labelKey: "common.attributes.composure", value: 50, operator: "<" },
    ],
  },
  TeamPlayer: {
    icon: <Users className="w-3 h-3" />,
    color: "text-fg bg-emerald-500/10 ring-emerald-500/30",
    category: "mental",
    requirements: [{ labelKey: "common.attributes.teamwork", value: 85, operator: ">=" }],
  },
  SafeHands: {
    icon: <Hand className="w-3 h-3" />,
    color: "text-sky-400 bg-sky-500/10 ring-sky-500/30",
    category: "goalkeeper",
    requirements: [{ labelKey: "common.attributes.handling", value: 85, operator: ">=" }],
  },
  CatReflexes: {
    icon: <Cat className="w-3 h-3" />,
    color: "text-violet-400 bg-violet-500/10 ring-violet-500/30",
    category: "goalkeeper",
    requirements: [{ labelKey: "common.attributes.reflexes", value: 85, operator: ">=" }],
  },
  AerialDominance: {
    icon: <Mountain className="w-3 h-3" />,
    color: "text-sky-400 bg-sky-500/10 ring-sky-500/30",
    category: "goalkeeper",
    requirements: [{ labelKey: "common.attributes.aerial", value: 85, operator: ">=" }],
  },
  CompleteForward: {
    icon: <Star className="w-3 h-3" />,
    color: "text-accent-400 bg-accent-500/10 ring-accent-500/30",
    category: "special",
    requirements: [
      { labelKey: "common.attributes.shooting", value: 75, operator: ">=" },
      { labelKey: "common.attributes.dribbling", value: 75, operator: ">=" },
      { labelKey: "common.attributes.pace", value: 70, operator: ">=" },
      { labelKey: "common.attributes.strength", value: 70, operator: ">=" },
    ],
  },
  Engine: {
    icon: <Cog className="w-3 h-3" />,
    color: "text-fg bg-primary-500/10 ring-primary-500/30",
    category: "special",
    requirements: [
      { labelKey: "common.attributes.stamina", value: 85, operator: ">=" },
      { labelKey: "common.attributes.pace", value: 70, operator: ">=" },
      { labelKey: "common.attributes.teamwork", value: 75, operator: ">=" },
    ],
  },
  SetPieceSpecialist: {
    icon: <CircleDot className="w-3 h-3" />,
    color: "text-fg bg-lime-500/10 ring-lime-500/30",
    category: "special",
    requirements: [
      { labelKey: "common.attributes.passing", value: 80, operator: ">=" },
      { labelKey: "common.attributes.shooting", value: 75, operator: ">=" },
      { labelKey: "common.attributes.vision", value: 75, operator: ">=" },
    ],
  },
  Wonderkid: {
    icon: <Rocket className="w-3 h-3" />,
    color: "text-pink-400 bg-pink-500/10 ring-pink-500/30",
    category: "special",
    requirements: [
      { labelKey: "youthAcademy.age", value: WONDERKID_MAX_AGE, operator: "<=" },
      { potentialTier: WONDERKID_POTENTIAL_TIER },
      { labelKey: "youthAcademy.growth", value: WONDERKID_MIN_GROWTH_ROOM, operator: ">=" },
    ],
  },
};

function formatRequirement(requirement: TraitRequirement, translate: Translate): string {
  if ("potentialTier" in requirement) {
    return translate("common.potentialTier", { tier: requirement.potentialTier });
  }
  const value =
    requirement.operator === ">="
      ? `${requirement.value}+`
      : `${requirement.operator} ${requirement.value}`;

  return `${translate(requirement.labelKey)} ${value}`;
}

function buildTraitTooltip(traitName: string, translate: Translate): string {
  const baseDescription = translate(`traits.${traitName}.desc`);
  const requirements =
    TRAIT_META[traitName]?.requirements.map((requirement) =>
      formatRequirement(requirement, translate),
    ) ?? [];

  if (requirements.length === 0) {
    return baseDescription;
  }

  return `${baseDescription} | ${requirements.join(", ")}`;
}

export function TraitBadge({
  trait: traitName,
  size = "sm",
}: {
  trait: string;
  size?: "sm" | "xs";
}) {
  const { t } = useTranslation();
  const meta = TRAIT_META[traitName];

  if (!meta) {
    return null;
  }

  const sizeClasses =
    size === "xs" ? "text-[9px] px-1.5 py-0.5 gap-0.5" : "text-[10px] px-2 py-0.5 gap-1";
  const tooltip = buildTraitTooltip(traitName, t);

  return (
    <span
      className={`inline-flex items-center font-heading font-bold uppercase tracking-wider rounded-full ring-1 ${meta.color} ${sizeClasses}`}
      role="img"
      title={tooltip}
      aria-label={tooltip}
    >
      {meta.icon}
      {t(`traits.${traitName}.label`)}
    </span>
  );
}

export function TraitList({
  traits,
  size = "sm",
  max,
  oneLine = false,
}: {
  traits: string[];
  size?: "sm" | "xs";
  max?: number;
  /** Keep the badges on one line, as a table row does. */
  oneLine?: boolean;
}) {
  if (!traits || traits.length === 0) {
    return null;
  }

  const displayed = max ? traits.slice(0, max) : traits;
  const hidden = max ? traits.slice(max) : [];

  return (
    <div className={`flex gap-1 ${oneLine ? "flex-nowrap" : "flex-wrap"}`}>
      {displayed.map((trait) => (
        <TraitBadge key={trait} trait={trait} size={size} />
      ))}
      {hidden.length > 0 ? (
        <span className="self-center font-heading text-caption text-fg-muted">
          +{hidden.length}
        </span>
      ) : null}
    </div>
  );
}
