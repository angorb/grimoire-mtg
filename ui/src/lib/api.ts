import type { AppError } from "./bindings";

type CommandResult<T> = { status: "ok"; data: T } | { status: "error"; error: AppError };

/** Unwraps a typed command result, throwing the plain-language error (ARCH-05). */
export async function unwrap<T>(result: Promise<CommandResult<T>>): Promise<T> {
  const r = await result;
  if (r.status === "error") throw new CommandError(r.error);
  return r.data;
}

export class CommandError extends Error {
  readonly details: string;

  constructor(error: AppError) {
    super(error.message);
    this.details = error.details;
  }
}

/** Plain-language message and copyable details for any thrown value. */
export function describeError(e: unknown): AppError {
  if (e instanceof CommandError) return { message: e.message, details: e.details };
  if (e instanceof Error)
    return { message: "Something went wrong.", details: e.stack ?? e.message };
  return { message: "Something went wrong.", details: String(e) };
}
