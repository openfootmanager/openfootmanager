import type { SquadFitness } from "../../services/squadService";
import type { TrainingFocus } from "../../store/generated/TrainingFocus";
import type { TrainingSchedule } from "../../store/generated/TrainingSchedule";

type Translate = (key: string, params?: Record<string, string | number>) => string;

export interface TrainingAdviceParams {
  /** What the backend says about the squad's fitness: the staff's inbox message goes by it too. */
  warning: SquadFitness["warning"];
  criticalCount: number;
  avgCondition: number;
  exhaustedCount: number;
  currentSchedule: TrainingSchedule;
  currentFocus: TrainingFocus;
}

export interface TrainingAdvice {
  level: "ok" | "warn" | "critical";
  message: string;
}

export function getTrainingStaffAdvice(
  t: Translate,
  {
    warning,
    criticalCount,
    avgCondition,
    exhaustedCount,
    currentSchedule,
    currentFocus,
  }: TrainingAdviceParams,
): TrainingAdvice | null {
  if (warning === "Critical") {
    const scheduleAdvice =
      currentSchedule === "Intense"
        ? t("training.staffAdvice.scheduleAdvice.criticalIntense")
        : currentSchedule === "Balanced"
          ? t("training.staffAdvice.scheduleAdvice.criticalBalanced")
          : t("training.staffAdvice.scheduleAdvice.criticalLight");

    return {
      level: "critical",
      message: t("training.staffAdvice.critical", {
        criticalCount,
        scheduleAdvice,
      }),
    };
  }

  if (warning === "Warning") {
    const scheduleAdvice =
      currentSchedule === "Intense"
        ? t("training.staffAdvice.scheduleAdvice.warnIntense")
        : currentSchedule === "Balanced"
          ? t("training.staffAdvice.scheduleAdvice.warnBalanced")
          : t("training.staffAdvice.scheduleAdvice.warnLight");

    return {
      level: "warn",
      message: t("training.staffAdvice.warn", {
        avgCondition,
        exhaustedCount,
        scheduleAdvice,
      }),
    };
  }

  if (avgCondition >= 80 && currentSchedule === "Light" && currentFocus !== "Recovery") {
    return {
      level: "ok",
      message: t("training.staffAdvice.ok"),
    };
  }

  return null;
}
