/** Reads the shared vectors in tests/sdk-vectors, and fakes the endpoints they describe. */
import { readFileSync, readdirSync } from 'node:fs';
import { AuthError, type ErrorResponse, type Fetch } from '../src/index.ts';

/** The vectors' root. */
const ROOT = new URL('../../../tests/sdk-vectors/', import.meta.url);

/** One vector file. */
export type Case = {
  /** File name, for test names. */
  name: string;
  /** The Unix time the clock returns, in seconds. */
  now: number;
  input: Record<string, unknown>;
  expected:
    { ok: unknown } | { error: { code: string; reason?: string; response?: ErrorResponse } };
};

/** Every case of `category`, in file name order. */
export function cases(category: string): Case[] {
  const directory = new URL(`${category}/`, ROOT);
  return readdirSync(directory)
    .filter((name) => name.endsWith('.json'))
    .sort()
    .map(
      (name) =>
        ({
          name,
          ...(JSON.parse(readFileSync(new URL(name, directory), 'utf8')) as object)
        }) as Case
    );
}

/** The case of `category` named `name`. */
export function vector(category: string, name: string): Case {
  const found = cases(category).find((candidate) => candidate.name === `${name}.json`);
  if (found === undefined) throw new Error(`no vector ${category}/${name}`);
  return found;
}

/** The issuer every token vector is for, and its metadata document. */
export const ISSUER = 'https://auth.example.com';
export const DOCUMENT = vector('discovery', 'valid').input.document;
export const DISCOVERY_URL = `${ISSUER}/.well-known/openid-configuration`;
export const JWKS_URI = `${ISSUER}/.well-known/jwks.json`;
export const TOKEN_URL = `${ISSUER}/oauth/token`;
/** The callback of the vectors' client, `notes-web`. */
export const REDIRECT_URI = 'https://client.example.com/callback';

/** The text body of a request, as the SDK sends every one. */
export const text = (init: RequestInit) => (typeof init.body === 'string' ? init.body : '');

/** An RSA key a fake auth signs tokens with. */
export class Signer {
  readonly #keys: CryptoKeyPair;
  readonly #jwk: JsonWebKey;

  private constructor(keys: CryptoKeyPair, jwk: JsonWebKey) {
    this.#keys = keys;
    this.#jwk = jwk;
  }

  /** A signer with a fresh key. */
  static async generate(): Promise<Signer> {
    const keys = await crypto.subtle.generateKey(
      {
        name: 'RSASSA-PKCS1-v1_5',
        modulusLength: 2048,
        publicExponent: new Uint8Array([1, 0, 1]),
        hash: 'SHA-256'
      },
      true,
      ['sign', 'verify']
    );
    return new Signer(keys, await crypto.subtle.exportKey('jwk', keys.publicKey));
  }

  /** The key set publishing the key as `kid`. */
  jwks(kid: string) {
    return { keys: [{ ...this.#jwk, kid, use: 'sig', alg: 'RS256' }] };
  }

  /** A compact JWS of `claims`, whose header names `typ` and `kid`. */
  async sign(typ: string, kid: string, claims: object): Promise<string> {
    const part = (value: object) => Buffer.from(JSON.stringify(value)).toString('base64url');
    const input = `${part({ alg: 'RS256', typ, kid })}.${part(claims)}`;
    const signature = await crypto.subtle.sign(
      'RSASSA-PKCS1-v1_5',
      this.#keys.privateKey,
      new TextEncoder().encode(input)
    );
    return `${input}.${Buffer.from(signature).toString('base64url')}`;
  }
}

/** A fake `fetch` answering each URL with its route's response to the request, counting requests. */
export class FakeFetch {
  readonly requests: { url: string; init: RequestInit }[] = [];
  readonly routes: Record<string, (init: RequestInit) => Response | Promise<Response>>;

  constructor(routes: Record<string, (init: RequestInit) => Response | Promise<Response>>) {
    this.routes = routes;
  }

  /** Serves `documents` as JSON at their URLs. */
  static serving(documents: Record<string, unknown>): FakeFetch {
    return new FakeFetch(
      Object.fromEntries(
        Object.entries(documents).map(([url, body]) => [url, () => Response.json(body)])
      )
    );
  }

  /** The discovery document and `jwks`, as auth serves them; no key endpoint without `jwks`. */
  static issuer(jwks?: unknown): FakeFetch {
    return FakeFetch.serving(
      jwks === undefined
        ? { [DISCOVERY_URL]: DOCUMENT }
        : { [DISCOVERY_URL]: DOCUMENT, [JWKS_URI]: jwks }
    );
  }

  /** The form and headers of the last request to `url`, if any. */
  sent(url: string): { form: Record<string, string>; headers: Headers } | undefined {
    const request = this.requests.findLast((candidate) => candidate.url === url);
    if (request === undefined) return undefined;
    return {
      form: Object.fromEntries(new URLSearchParams(text(request.init))),
      headers: new Headers(request.init.headers)
    };
  }

  /** Requests sent to `url`. */
  count(url: string): number {
    return this.requests.filter((request) => request.url === url).length;
  }

  readonly fetch: Fetch = (url, init) => {
    this.requests.push({ url, init });
    const route = this.routes[url];
    return Promise.resolve(route ? route(init) : new Response(null, { status: 404 }));
  };
}

/** A key endpoint serving `documents[phase]`, and failing with 503 past the end. */
export class KeyServer extends FakeFetch {
  phase = 0;

  constructor(documents: unknown[], headers: HeadersInit = {}) {
    super({
      [JWKS_URI]: () => {
        const document = documents[this.phase];
        return document === undefined
          ? new Response(null, { status: 503 })
          : Response.json(document, { headers });
      }
    });
  }

  get served(): number {
    return this.count(JWKS_URI);
  }
}

/** A clock tests move by hand, in seconds. */
export class ManualClock {
  seconds: number;

  constructor(seconds: number) {
    this.seconds = seconds;
  }

  readonly now = () => this.seconds * 1000;
}

/** What `run` returns or throws, in the vectors' `expected` form. */
export async function outcome(run: () => Promise<unknown>): Promise<Case['expected']> {
  try {
    return { ok: await run() };
  } catch (error) {
    if (!(error instanceof AuthError)) throw error;
    const { code, reason, response } = error;
    return {
      error: {
        code,
        ...(reason === undefined ? {} : { reason }),
        ...(response === undefined ? {} : { response })
      }
    };
  }
}
