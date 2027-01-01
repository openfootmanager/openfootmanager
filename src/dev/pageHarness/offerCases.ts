import type { MessageData } from "../../store/gameStore";
import type { BoardPreview } from "../../store/generated/BoardPreview";
import { boardCase } from "./boardCases";
import { gameState } from "./fixture.generated";
import { type CommandHandlers, UNANSWERED } from "./harnessIpc";
import type { HarnessBoard, HarnessOffer } from "./harnessPage";

/** The club offering the job: a rival of the user's in the generated career. */
const OFFERING_CLUB = gameState.teams.filter((team) => team.id !== gameState.manager.team_id)[0];

const TODAY = gameState.clock.current_date.slice(0, 10);

/** A job offer as the backend writes it (`ofm_core::job_offers`): keys and params, no prose. */
export const JOB_OFFER: MessageData = {
  id: `job_offer_${OFFERING_CLUB.id}_${TODAY}`,
  subject: "",
  body: "",
  sender: "",
  sender_role: "",
  date: TODAY,
  read: true,
  category: "JobOffer",
  priority: "High",
  subject_key: "be.msg.jobOffer.subject",
  body_key: "be.msg.jobOffer.body",
  sender_key: "be.sender.boardOfDirectors",
  sender_role_key: "be.role.chairman",
  i18n_params: { team: OFFERING_CLUB.name, city: OFFERING_CLUB.city, league_position: "9" },
  actions: [
    {
      id: `respond_${OFFERING_CLUB.id}`,
      label: "",
      label_key: "be.msg.event.respond",
      action_type: {
        ChooseOption: {
          options: [
            {
              id: "accept",
              label: "",
              description: "",
              label_key: "be.msg.jobOffer.accept",
              description_key: "be.msg.jobOffer.acceptDescription",
            },
            {
              id: "decline",
              label: "",
              description: "",
              label_key: "be.msg.jobOffer.decline",
              description_key: "be.msg.jobOffer.declineDescription",
            },
          ],
        },
      },
      resolved: false,
    },
  ],
  context: {
    team_id: OFFERING_CLUB.id,
    team_name: OFFERING_CLUB.name,
    player_id: null,
    fixture_id: null,
    match_result: null,
  },
};

/** What a board in Home's state `board` would have asked of a manager who was not there yet. */
function askedAs(board: HarnessBoard): BoardPreview | null {
  const { expectation } = boardCase(board);
  return expectation && { expectation, wage_budget_percent: 100 };
}

/** Each offer's preview: the targets Home's own cases are drawn with, before the club is taken. */
const PREVIEWS: Record<HarnessOffer, BoardPreview | null> = {
  beforeSeason: askedAs("unjudged"),
  midSeason: askedAs("takeover"),
  noTarget: null,
};

/** The generated career with one job offer in its inbox, and what the board that made it would ask. */
export function offerHandlers(offer: HarnessOffer): CommandHandlers {
  return {
    get_active_game: () => ({ ...gameState, messages: [JOB_OFFER] }),
    get_messages_page: () => [JOB_OFFER],
    get_job_board_preview: ({ teamId }) =>
      teamId === OFFERING_CLUB.id ? PREVIEWS[offer] : UNANSWERED,
  };
}
