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
  TRAIT_REQUIREMENTS,
  WONDERKID_MAX_AGE,
  WONDERKID_MIN_GROWTH_ROOM,
  WONDERKID_POTENTIAL_TIER,
} from "../store/generated/GameRules";
import type { AttributeKey } from "../store/generated/AttributeKey";
import type { PlayerTier } from "../store/generated/PlayerTier";

type TraitCategory = "physical" | "technical" | "mental" | "goalkeeper" | "special";

interface TraitMeta {
  icon: ReactNode;
  color: string;
  category: TraitCategory;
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
  },
  Tank: {
    icon: <Dumbbell className="w-3 h-3" />,
    color: "text-orange-400 bg-orange-500/10 ring-orange-500/30",
    category: "physical",
  },
  Agile: {
    icon: <Wind className="w-3 h-3" />,
    color: "text-fg bg-teal-500/10 ring-teal-500/30",
    category: "physical",
  },
  Tireless: {
    icon: <Heart className="w-3 h-3" />,
    color: "text-fg bg-green-500/10 ring-green-500/30",
    category: "physical",
  },
  Playmaker: {
    icon: <Eye className="w-3 h-3" />,
    color: "text-purple-400 bg-purple-500/10 ring-purple-500/30",
    category: "technical",
  },
  Sharpshooter: {
    icon: <Target className="w-3 h-3" />,
    color: "text-red-400 bg-red-500/10 ring-red-500/30",
    category: "technical",
  },
  Dribbler: {
    icon: <Sparkles className="w-3 h-3" />,
    color: "text-yellow-400 bg-yellow-500/10 ring-yellow-500/30",
    category: "technical",
  },
  BallWinner: {
    icon: <Crosshair className="w-3 h-3" />,
    color: "text-amber-400 bg-amber-500/10 ring-amber-500/30",
    category: "technical",
  },
  Rock: {
    icon: <Shield className="w-3 h-3" />,
    color: "text-slate-400 bg-slate-500/10 ring-slate-500/30",
    category: "technical",
  },
  Leader: {
    icon: <Crown className="w-3 h-3" />,
    color: "text-accent-400 bg-accent-500/10 ring-accent-500/30",
    category: "mental",
  },
  CoolHead: {
    icon: <Brain className="w-3 h-3" />,
    color: "text-blue-400 bg-blue-500/10 ring-blue-500/30",
    category: "mental",
  },
  Visionary: {
    icon: <Eye className="w-3 h-3" />,
    color: "text-fg bg-indigo-500/10 ring-indigo-500/30",
    category: "mental",
  },
  HotHead: {
    icon: <Flame className="w-3 h-3" />,
    color: "text-red-500 bg-red-500/10 ring-red-500/30",
    category: "mental",
  },
  TeamPlayer: {
    icon: <Users className="w-3 h-3" />,
    color: "text-fg bg-emerald-500/10 ring-emerald-500/30",
    category: "mental",
  },
  SafeHands: {
    icon: <Hand className="w-3 h-3" />,
    color: "text-sky-400 bg-sky-500/10 ring-sky-500/30",
    category: "goalkeeper",
  },
  CatReflexes: {
    icon: <Cat className="w-3 h-3" />,
    color: "text-violet-400 bg-violet-500/10 ring-violet-500/30",
    category: "goalkeeper",
  },
  AerialDominance: {
    icon: <Mountain className="w-3 h-3" />,
    color: "text-sky-400 bg-sky-500/10 ring-sky-500/30",
    category: "goalkeeper",
  },
  CompleteForward: {
    icon: <Star className="w-3 h-3" />,
    color: "text-accent-400 bg-accent-500/10 ring-accent-500/30",
    category: "special",
  },
  Engine: {
    icon: <Cog className="w-3 h-3" />,
    color: "text-fg bg-primary-500/10 ring-primary-500/30",
    category: "special",
  },
  SetPieceSpecialist: {
    icon: <CircleDot className="w-3 h-3" />,
    color: "text-fg bg-lime-500/10 ring-lime-500/30",
    category: "special",
  },
  Wonderkid: {
    icon: <Rocket className="w-3 h-3" />,
    color: "text-pink-400 bg-pink-500/10 ring-pink-500/30",
    category: "special",
  },
};

interface AttributeRequirement {
  attribute: AttributeKey;
  operator: ">=" | "<";
  value: number;
}

const ATTRIBUTE_REQUIREMENTS: Record<string, readonly AttributeRequirement[] | undefined> =
  TRAIT_REQUIREMENTS;

const WONDERKID_REQUIREMENTS: TraitRequirement[] = [
  { labelKey: "youthAcademy.age", value: WONDERKID_MAX_AGE, operator: "<=" },
  { potentialTier: WONDERKID_POTENTIAL_TIER },
  { labelKey: "youthAcademy.growth", value: WONDERKID_MIN_GROWTH_ROOM, operator: ">=" },
];

function requirementsOf(traitName: string): TraitRequirement[] {
  if (traitName === "Wonderkid") return WONDERKID_REQUIREMENTS;
  return (ATTRIBUTE_REQUIREMENTS[traitName] ?? []).map(({ attribute, operator, value }) => ({
    labelKey: `common.attributes.${attribute}`,
    operator,
    value,
  }));
}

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
  const requirements = requirementsOf(traitName).map((requirement) =>
    formatRequirement(requirement, translate),
  );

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
