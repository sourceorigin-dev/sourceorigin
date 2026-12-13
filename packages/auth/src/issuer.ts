/** Discovery, and the issuer handle every resource and client shares. */
import { Client, type ClientConfig } from './client.ts';
import { AuthError } from './error.ts';
import { Http, type HttpOptions, type Reply } from './http.ts';
import * as json from './json.ts';
import { KeyCache } from './keys.ts';
import {
  type AccountLookup,
  ACCOUNTS_PATH,
  ACR,
  ALGORITHMS,
  CLAIMS,
  CLIENT_AUTH_METHODS,
  CODE_CHALLENGE_METHODS,
  GRANT_TYPES,
  MAX_LOOKUP_IDS,
  OPENID_CONFIGURATION_PATH,
  type PublicAccount,
  RESPONSE_MODES,
  RESPONSE_TYPES,
  SCOPES,
  type ServerMetadata,
  SUBJECT_TYPES
} from './protocol.ts';
import { Resource, type ResourceConfig } from './resource.ts';
import type { Clock } from './time.ts';
import { TokenValidator } from './token.ts';

const serverMetadata: json.Decoder<ServerMetadata> = json.object({
  issuer: json.string,
  authorization_endpoint: json.url,
  token_endpoint: json.url,
  revocation_endpoint: json.url,
  introspection_endpoint: json.optional(json.url),
  userinfo_endpoint: json.url,
  pushed_authorization_request_endpoint: json.optional(json.url),
  device_authorization_endpoint: json.optional(json.url),
  registration_endpoint: json.optional(json.url),
  require_pushed_authorization_requests: json.withDefault(json.boolean, false),
  end_session_endpoint: json.url,
  jwks_uri: json.url,
  service_documentation: json.url,
  op_policy_uri: json.optional(json.url),
  op_tos_uri: json.optional(json.url),
  scopes_supported: json.known(SCOPES),
  response_types_supported: json.known(RESPONSE_TYPES),
  response_modes_supported: json.known(RESPONSE_MODES),
  grant_types_supported: json.known(GRANT_TYPES),
  token_endpoint_auth_methods_supported: json.known(CLIENT_AUTH_METHODS),
  revocation_endpoint_auth_methods_supported: json.known(CLIENT_AUTH_METHODS),
  // Absent means no PKCE support (RFC 8414 §2), refused with a precise reason.
  code_challenge_methods_supported: json.withDefault(json.known(CODE_CHALLENGE_METHODS), []),
  subject_types_supported: json.known(SUBJECT_TYPES),
  id_token_signing_alg_values_supported: json.known(ALGORITHMS),
  claims_supported: json.known(CLAIMS),
  acr_values_supported: json.withDefault(json.known(ACR), []),
  claims_parameter_supported: json.boolean,
  request_parameter_supported: json.boolean,
  request_uri_parameter_supported: json.boolean,
  authorization_response_iss_parameter_supported: json.boolean,
  backchannel_logout_supported: json.withDefault(json.boolean, false),
  backchannel_logout_session_supported: json.withDefault(json.boolean, false)
});

/** The answer to an account lookup. */
const accountLookup: json.Decoder<AccountLookup> = json.object({
  accounts: json.array(json.object({ id: json.string, handle: json.string }))
});

/** Options for {@link Issuer.discover}. */
export type IssuerOptions = HttpOptions & {
  /** Reads time for every check; `Date.now` by default. Pin it in tests. */
  clock?: Clock;
};

/**
 * A discovered issuer: its checked metadata, signing keys, `fetch`, request deadline
 * and clock. Share one per process: resources and clients share its key cache.
 *
 * ```ts
 * const issuer = await Issuer.discover('https://auth.sourceorigin.dev');
 * const notes = issuer.resource({
 *   identifier: 'https://notes.example/api',
 *   scopes: defineScopes('notes:read')
 * });
 * ```
 */
export class Issuer {
  /** The checked metadata. */
  readonly metadata: ServerMetadata;
  /** The issuer's signing keys. */
  readonly keys: KeyCache;
  /** @internal Requests to auth's endpoints. */
  readonly http: Http;
  /** @internal The clock every check reads. */
  readonly clock: Clock;
  /** @internal Validates the issuer's tokens. */
  readonly tokens: TokenValidator;

  private constructor(metadata: ServerMetadata, http: Http, options: IssuerOptions) {
    this.metadata = metadata;
    this.http = http;
    this.clock = options.clock ?? Date.now;
    this.keys = new KeyCache(metadata.jwks_uri, options);
    const algorithms = ALGORITHMS.filter((algorithm) =>
      metadata.id_token_signing_alg_values_supported.includes(algorithm)
    );
    this.tokens = new TokenValidator(metadata.issuer, algorithms, this.keys, this.clock);
  }

  /**
   * Fetches and checks `issuer`'s metadata. The returned `issuer` must equal the
   * configured one exactly, without normalization (`issuer_mismatch`), `S256` PKCE
   * must be supported (`pkce_unsupported`), and every endpoint must use `https`
   * (`invalid_document`). Advertised values this version does not know are dropped.
   */
  static async discover(issuer: string, options: IssuerOptions = {}): Promise<Issuer> {
    if (!URL.canParse(issuer) || new URL(issuer).protocol !== 'https:' || /[?#]/.test(issuer)) {
      throw new AuthError(
        { code: 'discovery' },
        `issuer ${JSON.stringify(issuer)} must be an https URL without query or fragment`
      );
    }
    const url = Issuer.#under(issuer, OPENID_CONFIGURATION_PATH);
    const http = new Http(options);
    const reply = (await http.get(url)).ok();
    return new Issuer(Issuer.#check(issuer, reply), http, options);
  }

  /** @internal `path` under the issuer identifier, where auth serves its own routes. */
  url(path: string): string {
    return Issuer.#under(this.issuer, path);
  }

  /** `path` under `issuer`, whatever slash it ends with. */
  static #under(issuer: string, path: string): string {
    return `${issuer.replace(/\/+$/, '')}${path}`;
  }

  /** Parses a metadata document and checks it belongs to `issuer`. */
  static #check(issuer: string, reply: Reply): ServerMetadata {
    let metadata: ServerMetadata;
    try {
      metadata = serverMetadata(reply.json(), 'metadata');
    } catch (error) {
      throw new AuthError(
        { code: 'discovery', reason: 'invalid_document' },
        'issuer metadata is invalid',
        { cause: error }
      );
    }
    if (metadata.issuer !== issuer) {
      throw new AuthError(
        { code: 'discovery', reason: 'issuer_mismatch' },
        `metadata names issuer ${JSON.stringify(metadata.issuer)}, expected ${JSON.stringify(issuer)}`
      );
    }
    if (!metadata.code_challenge_methods_supported.includes('S256')) {
      throw new AuthError(
        { code: 'discovery', reason: 'pkce_unsupported' },
        'the issuer does not support PKCE with S256'
      );
    }
    const endpoints = {
      authorization_endpoint: metadata.authorization_endpoint,
      token_endpoint: metadata.token_endpoint,
      revocation_endpoint: metadata.revocation_endpoint,
      introspection_endpoint: metadata.introspection_endpoint,
      userinfo_endpoint: metadata.userinfo_endpoint,
      end_session_endpoint: metadata.end_session_endpoint,
      jwks_uri: metadata.jwks_uri,
      pushed_authorization_request_endpoint: metadata.pushed_authorization_request_endpoint,
      device_authorization_endpoint: metadata.device_authorization_endpoint,
      registration_endpoint: metadata.registration_endpoint
    };
    // Credentials and keys must not cross the network in the clear (OIDC Discovery 1.0 §3).
    for (const [name, endpoint] of Object.entries(endpoints)) {
      if (endpoint !== undefined && new URL(endpoint).protocol !== 'https:') {
        throw new AuthError(
          { code: 'discovery', reason: 'invalid_document' },
          `issuer metadata's ${name} does not use https`
        );
      }
    }
    return metadata;
  }

  /** The issuer identifier, exactly as tokens carry it in `iss`. */
  get issuer(): string {
    return this.metadata.issuer;
  }

  /**
   * What is public about the accounts `ids`: the current handle of each, to show
   * beside the ID a record keeps, which a rename never changes. An account that is
   * disabled, scheduled for deletion or deleted is left out, as an ID no account has
   * is, so show such an ID as a former account. IDs are asked for 100 at a time. A
   * directory that can't be read throws a `network` error.
   *
   * ```ts
   * const [author] = await issuer.accounts([note.authorId]);
   * const byline = author ? `@${author.handle}` : 'a former account';
   * ```
   */
  async accounts(ids: readonly string[]): Promise<PublicAccount[]> {
    const accounts: PublicAccount[] = [];
    for (let start = 0; start < ids.length; start += MAX_LOOKUP_IDS) {
      const query = new URLSearchParams(
        ids.slice(start, start + MAX_LOOKUP_IDS).map((id) => ['id', id])
      );
      const url = `${this.url(ACCOUNTS_PATH)}?${query.toString()}`;
      const reply = (await this.http.get(url)).ok();
      try {
        accounts.push(...accountLookup(reply.json(), 'accounts').accounts);
      } catch (error) {
        throw new AuthError({ code: 'network', url }, `${url} answered an unexpected body`, {
          cause: error
        });
      }
    }
    return accounts;
  }

  /** Signs users in as the client `config` describes. */
  client(config: ClientConfig): Client {
    return Client.from(this, config);
  }

  /** Validates access tokens for the resource `config` describes. */
  resource<const S extends string = never, X = undefined>(
    config: ResourceConfig<S, X>
  ): Resource<S, X> {
    return Resource.from(this.tokens, config);
  }
}
