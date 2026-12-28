import { OneAtATime } from "../../../state/oneAtATime";

/** The window draws with one graphics context at a time: a picture's or the viewer's. */
export const turns = new OneAtATime();
