# Changing an app's settings

Change what your app may do, pause it, or delete it, from its **Settings** tab
in the developer console. Each change takes effect at once, for users already
signed in too.

![The Settings tab of the app Notes: the settings form with its redirect URI, scopes and options, then the Danger zone with Disable and Delete](../../images/apps/app-settings.png)

## Before you start

- You need an app you [registered](register-an-app.md). Open it from **Your
  apps**, at `auth.sourceorigin.dev/developers`, then select its **Settings** tab.
- Every change needs a passkey confirmation from the last five minutes. If
  yours is older, your browser asks for your passkey before the change is
  sent.

## Change the settings

1. Change the settings in the form. [Settings](#settings) explains each one.
2. Select **Save changes**.

The page says **Your changes were saved.** A setting Origin Auth refuses is
explained beside its input, and nothing is saved.

What a change does to users already signed in:

- **Removing a redirect URI or a scope** stops the sign-ins under way that use
  it, and the codes not yet exchanged. A refresh token that holds a removed
  scope is refused at its next use, and stops working for good.
- **Turning off Refresh tokens**, under **Grant types**, refuses every refresh
  token at its next use, for good, so users sign in again.
- **Turning off Authorization code** stops the sign-ins under way, and the
  codes not yet exchanged. The app can't start a sign-in until you turn it on
  again.
- **Turning off Device code** stops the devices waiting for an approval. Those
  already signed in stay so until their refresh tokens end.
- **Turning on Require pushed authorization requests** stops the sign-ins under
  way that came through the browser.
- **Renaming the app** changes what the consent screen shows. Users who already
  consented aren't asked again.

## Disable an app

Disabling pauses an app: it can't sign users in, exchange codes or refresh
tokens until you enable it again.

1. Under **Danger zone**, select **Disable**.

The page says **The app was disabled.**, and the app shows **Disabled**.
Sign-ins under way and codes not yet exchanged stop. Access tokens the app
already holds keep working until they expire, within five minutes.

Disabling keeps your users' refresh tokens and consents. To pause an app because
its secret or a token leaked, [rotate the secret](rotate-secrets.md#after-a-leak)
too, or delete the app.

## Enable an app

1. Under **Danger zone**, select **Enable**.

The page says **The app was enabled.** Users' refresh tokens work again, and
users who consented aren't asked again.

## Revoke the registration access token

An app that [registered itself](dynamic-registration.md) has a registration
access token, which starts with `sorat_`. Whoever holds it can change the app's
settings, redirect URIs included, or delete the app. Revoke it if it leaked, or
if the app no longer needs it.

> **Warning:** revoking the token can't be undone, and the app can't get another
> one. From then on, you change its settings here.

1. Under **Danger zone**, find **Registration access token**. It says **None**
   when the app has no token.
2. Select **Revoke**.

The page says **The app's registration access token was revoked.** The app keeps
working: its users stay signed in, and its client secret and settings stay as
they are. If the token leaked, check the **Redirect URIs** too, and remove any
you don't recognize: someone may have changed them with the token.

## Delete an app

> **Warning:** deleting an app can't be undone, and its client ID is never
> used again, by you or anyone else.

1. Under **Danger zone**, select **Delete**.
2. Check the name in **Delete “\<name>”?**, then select **Delete for good**.

The console goes back to **Your apps** and says **The app was deleted.** The app
stops working at once: its refresh tokens are revoked, its secrets and the
consents users gave it are removed, and the devices users
[signed in to it with a code](device-sign-in.md) are signed out. Its name and
URIs are erased, so users' security histories show it only as an app. Deleting
it frees its place among your 10 apps.

## Check that it works

Open the app's **Overview** tab. It shows the app's scopes, redirect URIs and
back-channel logout URI as Origin Auth applies them, and says so when the app is
disabled or suspended. Then sign in to your app. A disabled app's sign-in stops
at Origin Auth, which answers instead of sending the browser back to your app:

```json
{"error":"invalid_request","error_description":"client_id is not a registered, enabled client"}
```

## Troubleshooting

- **The app shows Suspended.** An administrator suspended it, for example
  because it was abused. It can't sign users in, and you can't enable it until
  they lift the suspension, after which it is disabled until you enable it. You
  can still change its settings and delete it. Write to contact@sourceorigin.dev to
  restore it.
- **A redirect URI is refused with "must be written as …".** Write it as the
  message shows, which is how your app's library sends it: for example
  `https://app.example/`, not `https://APP.example`.
- **Users sign in again after a change.** Removing a scope or turning off
  refresh tokens ends the refresh tokens that relied on them.

## Settings

| Setting | What it does |
| --- | --- |
| **App name** | The name the consent screen shows: at most 80 characters, without invisible characters that reorder text, and without SourceOrigin or another well-known brand, such as Google or GitHub, even disguised (`S0urce0r1gin`, or with look-alike letters from another alphabet). |
| **Redirect URIs** | Up to 16 places, one per line, where Origin Auth sends users back after they sign in. An app with the **Authorization code** grant type needs at least one; an app without it needs none. Each is matched exactly, but for the port of an HTTP loopback IP in an app without a backend. It must use HTTPS, HTTP on a loopback IP such as `127.0.0.1` ([local development](local-development.md)), or, for an app without a backend, its own scheme named after a reversed domain, such as `com.example.notes:/callback` ([native apps](native-apps.md)). It can't contain a user name, a password or a fragment. |
| **Post-logout URIs** | Up to 16 pages, one per line, where users may return after signing out, under the same rules, but always matched exactly, port included. None by default. |
| **Scopes** | What the app may ask for: `openid` (the user's stable ID), `profile` (their handle, display name and profile picture), `email` (their email address, when they have one) and `offline_access` (refresh tokens, with the **Refresh tokens** grant type). `openid`, `profile` and `email` by default, and `offline_access` for an app with a backend. An API's own scopes aren't set here: the API's owner [gives the app access](apis.md#give-an-app-access) to them. |
| **Grant types** | How the app gets tokens, at least one. **Authorization code**: users sign in on Origin Auth, which sends them back to a redirect URI with a code the app exchanges. On by default. **Refresh tokens**: the app stays signed in without sending users back to Origin Auth, when it requests `offline_access`. On by default for an app with a backend, off for one without. **Device code**: the app signs users in on a device without a browser, which shows a code they approve on Origin Auth ([signing in on a device](device-sign-in.md)). Off by default. **Client credentials**: the app's backend gets tokens for itself, with its secret and no user ([calling an API as your app](service-tokens.md)). Off by default, and only for an app with a backend. **Token exchange** lets a backend [call another API for a user](delegation.md). Off by default. |
| **Require pushed authorization requests** | The app must post its sign-in requests to `/oauth/par` (RFC 9126), so none of their parameters travel through the browser. The SDKs push their requests whenever Origin Auth offers it. Off by default. |
| **Back-channel logout URI** | Where Origin Auth tells the app that a user's session ended ([back-channel logout](back-channel-logout.md)). Origin Auth's server posts to it, so it uses HTTPS and, when its host is an IP address, a public one. None by default. |

The kind of app, with a backend or without, can't change: register a new app
instead.
