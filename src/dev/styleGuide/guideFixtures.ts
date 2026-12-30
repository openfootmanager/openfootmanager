import { mockIPC } from "@tauri-apps/api/mocks";
import { moraleBands } from "../pageHarness/fixture.generated";
import { createHarnessIpc } from "../pageHarness/harnessIpc";

/** The standalone guide has no running game. Give the primitives the same table as the pages. */
export function installGuideFixtures() {
  mockIPC(createHarnessIpc({ get_morale_bands: () => moraleBands }).handle);
}
