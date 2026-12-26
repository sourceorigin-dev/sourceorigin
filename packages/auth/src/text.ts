/** Reading text the way the Rust SDK does, and hashing it. */

/** Lowercases ASCII letters only, as HTTP's case-insensitive comparisons do. */
export function asciiLowercase(value: string): string {
  return value.replace(/[A-Z]/g, (letter) => letter.toLowerCase());
}

/**
 * @internal `value` as Rust parses an unsigned integer up to `max`: ASCII digits after
 * an optional `+`, leading zeros included.
 */
export function readUnsigned(value: string, max: bigint): number | undefined {
  const digits = /^\+?([0-9]+)$/.exec(value)?.[1];
  if (digits === undefined) return undefined;
  const significant = digits.replace(/^0+/, '') || '0';
  if (significant.length > max.toString().length || BigInt(significant) > max) return undefined;
  return Number(significant);
}

/** The SHA-256 of `text`. */
export async function sha256(text: string): Promise<Uint8Array> {
  return new Uint8Array(await crypto.subtle.digest('SHA-256', new TextEncoder().encode(text)));
}
