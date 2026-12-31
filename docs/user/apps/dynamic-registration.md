# Letting an app register itself

An app that can't be registered ahead of time, such as a command-line tool, a
desktop app or an MCP client, can register itself with Origin Auth's
registration endpoint (RFC 7591), then read, change and delete its registration
with the token it gets back (RFC 7592).

## Before you start

- Registration without a token works only where Origin Auth's operators turned
  on open registration. Otherwise, use an initial access token or
  [register your app in the console](register-an-app.md).
- An app that registers itself without a token is public: it has no client
  secret, and signs in with PKCE.
- Know your app's redirect URI. It follows the
  [same rules](app-settings.md) as one typed in the console: HTTPS, or, for a
  [native app](native-apps.md), HTTP on a loopback IP such as
  `http://127.0.0.1/callback`, on any port, or its own URL scheme.

The registration endpoint is `/oauth/register`. Discovery advertises it as
`registration_endpoint`.

## Create an initial access token

In the [developer console](https://auth.sourceorigin.dev/developers/tokens),
open **Registration tokens**. Give the token a label, choose how long it
should work (up to 90 days) and set the number of registrations. Leave the
limit blank for unlimited uses. For one installation, keep the default of one.

![Registration token settings in the developer console](../../images/apps/registration-tokens.png)

Select **Create token** and confirm with your passkey if asked. Copy the `soiat_`
token now. Give it only to the app that needs it. Anyone with it can register
apps under your account. The separate `sorat_` token the app receives after
registration manages only that app.

The same page lists the apps registered with each token. Select an app's
name to open its overview. An app you delete appears as **Deleted app**.
To stop further registrations, select **Revoke** and confirm with your
passkey if asked. Existing apps and their management tokens keep working.

An account can have 10 usable tokens at once. A token stops counting when you
revoke it, when it expires or when it has no uses left. Origin Auth deletes a
token 90 days after it is revoked or expires, whichever comes first. Apps
registered with it keep working.

## Register your app

If you have an initial access token, add
`-H "Authorization: Bearer $INITIAL_ACCESS_TOKEN"` to the request below.
Each successful registration spends one use. The app belongs to the account
that issued the token and counts toward its limits. An operator can also
issue a token without an account. A confidential app can ask for
`client_secret_basic` and must save the `client_secret` from this response.

For open registration, post the app's metadata without a token:

```sh
curl https://auth.example/oauth/register \
  -H 'Content-Type: application/json' \
  -d '{
    "client_name": "Notes CLI",
    "redirect_uris": ["http://127.0.0.1:8080/callback"],
    "token_endpoint_auth_method": "none"
  }'
```

Origin Auth answers `201 Created` with the app's configuration:

```json
{
  "client_id": "c_k3v9q2m7x8r4t1w6y5z0",
  "client_id_issued_at": 1797465600,
  "registration_access_token": "sorat_…",
  "registration_client_uri": "https://auth.example/oauth/register/c_k3v9q2m7x8r4t1w6y5z0",
  "client_name": "Notes CLI",
  "redirect_uris": ["http://127.0.0.1:8080/callback"],
  "post_logout_redirect_uris": [],
  "token_endpoint_auth_method": "none",
  "grant_types": ["authorization_code"],
  "response_types": ["code"],
  "scope": "openid profile email",
  "require_pushed_authorization_requests": false
}
```

Keep `client_id` to sign in, and keep `registration_access_token` and
`registration_client_uri` to manage the registration. Origin Auth stores only
the token's digest, so it can't recover a lost token.

Origin Auth reads these fields, and ignores any other, `software_statement`
included:

| Field | Default | What it sets |
| --- | --- | --- |
| `client_name` | the client ID | The name the consent screen shows. |
| `redirect_uris` | none | Where users come back after signing in. |
| `post_logout_redirect_uris` | none | Where the browser may go after logout. |
| `token_endpoint_auth_method` | `client_secret_basic` | `none` for an app without a secret. |
| `grant_types` | `authorization_code` | You can add `authorization_code` and `refresh_token`. An update can keep or remove grants already enabled elsewhere. |
| `response_types` | `code` | `code` with the authorization code grant, none without. |
| `scope` | `openid profile email` for public apps, `openid profile email offline_access` for confidential apps | The scopes the app may request, space-separated. |
| `backchannel_logout_uri` | none | Where [logout tokens](back-channel-logout.md) are posted. |
| `require_pushed_authorization_requests` | `false` | Whether the app must [push](../reference/oidc.md#pushed-authorization-requests) its requests. |

## Limits of open registration

An app that registered itself without a token keeps these limits, on every
later change too:

- It is public: `token_endpoint_auth_method` is `none`.
- It uses the authorization code grant alone, so it never gets refresh tokens.
- It requests only `openid`, `profile` and `email`, and is given access to no API.
- Users see **Unverified app** whenever Origin Auth asks them for consent.

![The consent page warns that Notes is an unverified app without naming an owner](../../images/apps/open-consent.png)

Only an Origin Auth operator or administrator can lift these limits.

While these limits apply, Origin Auth deletes the registration after 30 days
without issuing the app a token. The 30 days start at registration if the app
has never signed anyone in. Reading or editing the registration doesn’t extend
its lifetime. If it expires, register again to get a new client ID.

## Read your registration

Send the registration access token to `registration_client_uri`:

```sh
curl https://auth.example/oauth/register/c_k3v9q2m7x8r4t1w6y5z0 \
  -H 'Authorization: Bearer sorat_…'
```

Origin Auth returns `200 OK` with the configuration and the same
`registration_access_token` you sent. To check the token without downloading
the configuration, use `HEAD` instead of `GET`. Neither request changes the token.

## Change your registration

Send the whole configuration back with `PUT`, with `client_id` as well:

```sh
curl -X PUT https://auth.example/oauth/register/c_k3v9q2m7x8r4t1w6y5z0 \
  -H 'Authorization: Bearer sorat_…' \
  -H 'Content-Type: application/json' \
  -d '{
    "client_id": "c_k3v9q2m7x8r4t1w6y5z0",
    "client_name": "Notes",
    "redirect_uris": ["http://127.0.0.1:8080/callback"],
    "token_endpoint_auth_method": "none"
  }'
```

Save the new `registration_access_token` from the response. A successful
`PUT` immediately invalidates the previous token.

A field you leave out takes its default. `token_endpoint_auth_method` can't
change: register a new app instead.

## Delete your registration

```sh
curl -X DELETE https://auth.example/oauth/register/c_k3v9q2m7x8r4t1w6y5z0 \
  -H 'Authorization: Bearer sorat_…'
```

Origin Auth answers `204 No Content`. The app stops working at once, as one
deleted in the console does, and its client ID is never given out again.

## Revoke a leaked token

Anyone who holds the `sorat_` token can change your app's redirect URIs, or
delete the app. If it leaks:

- **The app is in your developer console**, because it registered with your
  initial access token: [revoke the token](app-settings.md#revoke-the-registration-access-token)
  in the app's **Settings** tab.
- **The app isn't in your developer console**, such as one that registered
  without an initial access token, or with one an operator issued without an
  account: write to contact@sourceorigin.dev with its client ID. An Origin Auth
  operator or administrator can revoke its token.

The app keeps signing users in, but can no longer read, change or delete its own
registration, and can't get another token.

## Troubleshooting

- **"an account may have at most 10 usable registration tokens; revoke one to
  create another":** revoke a token you no longer need, or wait for one to
  expire or run out of uses.
- **`401` with `invalid_token` when registering:** you need
  a valid initial access token. A supplied token must work even in open mode.
  Register the app in the [developer console](register-an-app.md).
- **`401` with `invalid_token` when managing:** the token is not the app's
  latest, it was [revoked](#revoke-a-leaked-token), or the app was deleted. A
  lost token can't be recovered: ask an operator to delete the app, and register
  it again.
- **`invalid_redirect_uri`:** a redirect or post-logout URI breaks the
  [redirect URI rules](app-settings.md). The description names the URI.
- **`invalid_client_metadata`:** another field is invalid, or breaks a limit of
  open registration. The description says which.
