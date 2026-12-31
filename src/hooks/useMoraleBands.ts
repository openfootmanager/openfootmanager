import { getMoraleBands } from "../services/squadService";
import { createBackendTable } from "./createBackendTable";

const moraleBands = createBackendTable(() => getMoraleBands(), "morale bands");

/** Indexed by displayed morale. An empty table leaves numbers plain until the reply arrives. */
export const useMoraleBands = moraleBands.useTable;
export const resetMoraleBandsCache = moraleBands.reset;
