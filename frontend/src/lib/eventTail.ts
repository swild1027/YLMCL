export const EVENT_LIMIT = 200;
export function appendEventTail(previous: string[], line: string) {
  return [...previous.slice(-(EVENT_LIMIT - 1)), line];
}
