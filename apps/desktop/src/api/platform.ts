import { backend } from "./backend";

/**
 * Whether the app runs in its own window, with the backend that starts programs, shows
 * system notifications, opens native dialogs and reads files the user picked. False in a
 * browser (remote access), where only the daemon's API is there: modules leave out what
 * needs the backend.
 */
export const native: boolean = backend !== null;
