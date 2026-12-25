import { backend } from "./backend";

/** A command of the app's backend; only for code that runs in the app's window. */
export function invoke<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  if (!backend) return Promise.reject(new Error("only the app's window can do this"));
  return backend.invoke<T>(command, args);
}

/** Returns a function that stops the listening. */
export function subscribe<T>(event: string, handler: (payload: T) => void): () => void {
  return backend?.listen<T>(event, handler) ?? (() => {});
}
