import { store } from "../../state/store";
import { ui } from "../../ui/registry";
import { ImportSheet } from "./ImportSheet";

/** The id of the setup screen's block. */
export const SETUP = "setup";

export function openSetup(): void {
  store().openView(SETUP);
}

export function openImport(): void {
  ui.showDialog(({ close }) => <ImportSheet close={close} />);
}
