import { type AppError, commands, events } from './bindings';

export class BackendError extends Error {
  readonly code: AppError['code'] | 'unknown';

  constructor(cause: unknown) {
    const known = isAppError(cause);
    super(known ? cause.message : String(cause));
    this.name = 'BackendError';
    this.code = known ? cause.code : 'unknown';
  }
}

function isAppError(value: unknown): value is AppError {
  return typeof value === 'object' && value !== null && 'code' in value && 'message' in value;
}

export async function ask<T>(call: Promise<T>): Promise<T> {
  try {
    return await call;
  } catch (cause) {
    throw new BackendError(cause);
  }
}

export { commands, events };
