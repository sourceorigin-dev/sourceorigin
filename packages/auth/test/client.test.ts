/** The login client: pushed or query authorization requests, client authentication, errors and the exchange. */
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { test } from 'node:test';
import { Issuer, type ClientConfig, type IdTokenClaims } from '../src/index.ts';
import {
  DISCOVERY_URL,
  DOCUMENT,
  FakeFetch,
  ISSUER,
  JWKS_URI,
  REDIRECT_URI,
  TOKEN_URL,
  outcome,
  vector
} from './vectors.ts';

const PAR_URL = `${ISSUER}/oauth/par`;
const REQUEST_URI = 'urn:ietf:params:oauth:request_uri:pushed';
const REVOCATION_URL = (DOCUMENT as { revocation_endpoint: string }).revocation_endpoint;
const ID = vector('tokens', 'id-valid');
/** The claims of the vectors' ID token, as a sign-in validated them. */
const SIGNED_IN = (ID.expected as { ok: IdTokenClaims }).ok;
const PUBLIC: ClientConfig = { clientId: 'notes-web', redirectUri: REDIRECT_URI };

/** A client of the vectors' issuer at the vectors' time; `routes` add or replace endpoints. */
async function client(
  routes: Record<string, (init: RequestInit) => Response> = {},
  config: ClientConfig = PUBLIC,
  document: object = DOCUMENT as object
) {
  const fetch = new FakeFetch({
    [DISCOVERY_URL]: () => Response.json(document),
    [JWKS_URI]: () => Response.json(ID.input.jwks),
    [PAR_URL]: () => Response.json({ request_uri: REQUEST_URI, expires_in: 60 }, { status: 201 }),
    ...routes
  });
  const issuer = await Issuer.discover(ISSUER, { fetch: fetch.fetch, clock: () => ID.now * 1000 });
  return { fetch, client: issuer.client(config) };
}

/** The form and headers of the last request to `url`, which must have been sent. */
function sent(fetch: FakeFetch, url: string) {
  const request = fetch.sent(url);
  assert.ok(request, `no request to ${url}`);
  return request;
}

test('authorization requests are pushed when the issuer advertises it, and in the URL otherwise', async () => {
  const pushed = await client();
  const api = 'https://notes.example.com/api';
  const request = {
    scopes: ['profile', 'notes:read'],
    resource: api,
    stepUp: { acr_values: 'phr', max_age: 300 }
  } as const;
  const { url, pending } = await pushed.client.authorize(request);
  assert.equal(
    url,
    `${ISSUER}/oauth/authorize?client_id=notes-web&request_uri=${encodeURIComponent(REQUEST_URI)}`
  );
  const expected = {
    response_type: 'code',
    client_id: 'notes-web',
    redirect_uri: REDIRECT_URI,
    scope: 'notes:read openid profile',
    state: pending.state,
    nonce: pending.nonce,
    code_challenge: createHash('sha256').update(pending.verifier).digest('base64url'),
    code_challenge_method: 'S256',
    resource: api,
    acr_values: 'phr',
    max_age: '300'
  };
  assert.deepEqual(sent(pushed.fetch, PAR_URL).form, expected);
  assert.equal(pending.verifier.length, 43);

  const withoutPar = Object.fromEntries(
    Object.entries(DOCUMENT as object).filter(
      ([name]) => name !== 'pushed_authorization_request_endpoint'
    )
  );
  const query = await client({}, PUBLIC, withoutPar);
  const direct = await query.client.authorize(request);
  const parameters = Object.fromEntries(new URL(direct.url).searchParams);
  assert.deepEqual(parameters, {
    ...expected,
    state: direct.pending.state,
    nonce: direct.pending.nonce,
    code_challenge: createHash('sha256').update(direct.pending.verifier).digest('base64url')
  });
  assert.equal(query.fetch.count(PAR_URL), 0);
});

test('a confidential client authenticates with HTTP Basic, a public one with its ID alone', async () => {
  const refused = () => Response.json({ error: 'invalid_grant' }, { status: 400 });
  const confidential = await client(
    { [TOKEN_URL]: refused },
    { ...PUBLIC, clientSecret: 'a secret/+' }
  );
  await outcome(() => confidential.client.refresh('prt_v1_old', SIGNED_IN));
  // The secret stays out of the client's printable state.
  assert.ok(!JSON.stringify(confidential.client).includes('a secret'));
  assert.ok(!('clientSecret' in confidential.client.config));
  const basic = sent(confidential.fetch, TOKEN_URL);
  // RFC 6749 §2.3.1 form-encodes both before base64.
  assert.equal(basic.headers.get('authorization'), `Basic ${btoa('notes-web:a+secret%2F%2B')}`);
  // The form names the client either way, as a pushed request needs (RFC 9126 §2.1).
  assert.deepEqual(basic.form, {
    grant_type: 'refresh_token',
    refresh_token: 'prt_v1_old',
    client_id: 'notes-web'
  });

  const publicClient = await client({ [TOKEN_URL]: refused });
  await outcome(() => publicClient.client.refresh('prt_v1_old', SIGNED_IN));
  const form = sent(publicClient.fetch, TOKEN_URL);
  assert.equal(form.headers.get('authorization'), null);
  assert.equal(form.form.client_id, 'notes-web');
});

test('a refused request keeps its OAuth error; any other answer is a network error', async () => {
  const description = { error: 'invalid_request', error_description: 'request_uri is required' };
  const refused = await client({ [PAR_URL]: () => Response.json(description, { status: 400 }) });
  await assert.rejects(refused.client.authorize(), { code: 'oauth', response: description });
  const broken = await client({
    [TOKEN_URL]: () => new Response('<h1>Bad gateway</h1>', { status: 502 })
  });
  assert.deepEqual(await outcome(() => broken.client.refresh('prt_v1_old', SIGNED_IN)), {
    error: { code: 'network' }
  });
  const unpushed = await client({
    [PAR_URL]: () => Response.json({ request_uri: '', expires_in: 60 }, { status: 201 })
  });
  await assert.rejects(unpushed.client.authorize(), { code: 'network' });
});

test('a revocation succeeds on HTTP 200, whatever its body', async () => {
  const { client: revoking } = await client({
    [REVOCATION_URL]: () => new Response('revoked', { status: 200 })
  });
  await revoking.revoke('prt_v1_old');
});

test('a login completes with an ID token validated against the pending login', async () => {
  const response = {
    access_token: 'at',
    token_type: 'Bearer',
    expires_in: 300,
    scope: 'profile openid',
    id_token: ID.input.token
  };
  const { client: login, fetch } = await client({ [TOKEN_URL]: () => Response.json(response) });
  const callback = new URLSearchParams({ code: 'pac_v1_code', state: 'af0ifjsldkj', iss: ISSUER });
  const pending = {
    issuer: ISSUER,
    clientId: 'notes-web',
    redirectUri: REDIRECT_URI,
    state: 'af0ifjsldkj',
    nonce: String(ID.input.nonce),
    verifier: 'verifier',
    stepUp: { acr_values: 'urn:sourceorigin:acr:social' as const }
  };
  const tokens = await login.complete(pending, callback);
  assert.deepEqual(sent(fetch, TOKEN_URL).form, {
    grant_type: 'authorization_code',
    code: 'pac_v1_code',
    redirect_uri: REDIRECT_URI,
    code_verifier: 'verifier',
    client_id: 'notes-web'
  });
  assert.equal(tokens.idToken?.claims.sub, '01936f3e-8c00-7000-8000-000000000001');
  assert.equal(tokens.expiresAt, (ID.now + 300) * 1000);
  assert.equal(tokens.scopes.toString(), 'openid profile');
  // The sign-in is an hour old: a login asking for a recent one fails.
  const stale = { ...pending, stepUp: { acr_values: 'phr' as const, max_age: 60 } };
  assert.deepEqual(await outcome(() => login.complete(stale, callback)), {
    error: { code: 'invalid_token', reason: 'authentication_too_old' }
  });
  // Another client's pending login never reaches the token endpoint.
  const requests = fetch.count(TOKEN_URL);
  assert.deepEqual(
    await outcome(() => login.complete({ ...pending, clientId: 'other' }, callback)),
    {
      error: { code: 'callback', reason: 'state_mismatch' }
    }
  );
  assert.equal(fetch.count(TOKEN_URL), requests);
});

test('a hinted login sends its ID token, and completes only for the user it names', async () => {
  const response = {
    access_token: 'at',
    token_type: 'Bearer',
    expires_in: 300,
    scope: 'openid',
    id_token: ID.input.token,
    refresh_token: 'prt_v1_new'
  };
  const { client: login, fetch } = await client({
    [TOKEN_URL]: () => Response.json(response),
    [REVOCATION_URL]: () => new Response(null, { status: 200 })
  });
  const callback = new URLSearchParams({ code: 'pac_v1_code', state: 'af0ifjsldkj', iss: ISSUER });
  const signIn = { state: 'af0ifjsldkj', nonce: String(ID.input.nonce) };
  const hint = (await login.complete({ ...(await login.authorize()).pending, ...signIn }, callback))
    .idToken;
  assert.ok(hint);
  for (const [sub, completes] of [
    ['01936f3e-8c00-7000-8000-000000000009', false],
    [SIGNED_IN.sub, true]
  ] as const) {
    const { pending } = await login.authorize({ idTokenHint: hint });
    assert.equal(sent(fetch, PAR_URL).form.id_token_hint, ID.input.token);
    assert.equal(pending.subject, SIGNED_IN.sub);
    // The vectors' token names one user: pin the login to another to refuse it.
    const result = await outcome(() =>
      login.complete({ ...pending, ...signIn, subject: sub }, callback)
    );
    assert.equal('ok' in result, completes, sub);
    if (!completes) {
      assert.deepEqual(result, { error: { code: 'invalid_token', reason: 'subject_mismatch' } });
    }
    assert.equal(fetch.count(REVOCATION_URL), 1, `only the refused grant is revoked, ${sub}`);
  }
});

test('UserInfo must name the signed-in user', async () => {
  const { client: reading } = await client({
    [(DOCUMENT as { userinfo_endpoint: string }).userinfo_endpoint]: (init) => {
      const mine = new Headers(init.headers).get('authorization') === 'Bearer mine';
      return Response.json({ sub: mine ? SIGNED_IN.sub : 'someone-else' });
    }
  });
  assert.equal((await reading.userinfo('mine', SIGNED_IN)).sub, SIGNED_IN.sub);
  assert.deepEqual(await outcome(() => reading.userinfo('theirs', SIGNED_IN)), {
    error: { code: 'invalid_token', reason: 'subject_mismatch' }
  });
});

test('accounts are looked up under the issuer, 100 at a time', async () => {
  const ids = Array.from(
    { length: 150 },
    (_, index) => `0199a000-0000-7000-8000-${String(index).padStart(12, '0')}`
  );
  const url = (batch: string[]) =>
    `${ISSUER}/accounts?${new URLSearchParams(batch.map((id) => ['id', id])).toString()}`;
  const answer = (batch: string[]) => () =>
    Response.json({ accounts: batch.map((id) => ({ id, handle: 'ada' })) });
  const [first, rest] = [ids.slice(0, 100), ids.slice(100)];
  const fetch = new FakeFetch({
    [DISCOVERY_URL]: () => Response.json(DOCUMENT),
    [url(first)]: answer(first),
    [url(rest)]: answer(rest),
    [url(['malformed'])]: () => Response.json({ accounts: [{ id: 'malformed' }] })
  });
  const issuer = await Issuer.discover(ISSUER, { fetch: fetch.fetch });
  const found = await issuer.accounts(ids);
  assert.deepEqual(
    found.map((account) => account.id),
    ids
  );
  assert.equal(found[0]?.handle, 'ada');
  assert.equal(fetch.count(url(first)), 1);
  assert.deepEqual(await issuer.accounts([]), []);
  // No directory at this URL, then an answer that is not a lookup's.
  await assert.rejects(issuer.accounts(['unanswered']), { code: 'network' });
  await assert.rejects(issuer.accounts(['malformed']), { code: 'network' });
});

test('exchange authenticates the API and accepts only delegated access tokens', async () => {
  const resource = 'https://origin.sourceorigin.dev/';
  const type = 'urn:ietf:params:oauth:token-type:access_token';
  const reply = {
    access_token: 'delegated',
    issued_token_type: type,
    token_type: 'Bearer',
    expires_in: 60,
    scope: 'reviews:write'
  };
  const { client: api, fetch } = await client(
    {
      [TOKEN_URL]: () => Response.json(reply),
      [`${ISSUER}/oauth/introspect`]: () => Response.json({ active: false })
    },
    { clientId: PUBLIC.clientId, clientSecret: 'secret' }
  );
  const tokens = await api.exchangeToken('subject', resource, ['reviews:write']);
  assert.equal(tokens.accessToken, 'delegated');
  const request = sent(fetch, TOKEN_URL);
  assert.ok(request.headers.get('authorization')?.startsWith('Basic '));
  assert.deepEqual(request.form, {
    client_id: PUBLIC.clientId,
    grant_type: 'urn:ietf:params:oauth:grant-type:token-exchange',
    subject_token: 'subject',
    subject_token_type: type,
    resource,
    scope: 'reviews:write'
  });
  assert.equal(await api.isActive('subject'), false);
  reply.issued_token_type = 'urn:ietf:params:oauth:token-type:id_token';
  await assert.rejects(api.exchangeToken('subject', resource), { code: 'network' });
});
