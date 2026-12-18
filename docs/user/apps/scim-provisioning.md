# Receiving accounts over SCIM

Have Origin Auth create, update and deactivate your app's users for you, so an
account that may no longer use your app loses its user there at once, without
signing in again. Origin Auth acts as a SCIM 2.0 client (RFC 7643 and 7644) and
pushes to your app's SCIM endpoint.

## Before you start

- You need an [app you registered](register-an-app.md), whose server serves a
  SCIM 2.0 `/Users` endpoint, such as Grafana's, GitLab's or Mattermost's.
- The endpoint must be reachable over HTTPS from the public internet, as for
  [back-channel logout](back-channel-logout.md#before-you-start).
- A bearer token the endpoint accepts.

For now, an operator sets up provisioning for you: the developer console can't
yet. Give them the endpoint's base URL, which `/Users` follows, and the token,
through a channel you trust. They choose with you what becomes of a user once
its account may no longer use your app: it is deactivated (`active: false`),
or deleted.

## Which accounts your app gets

Origin Auth provisions every account that approved your app, once it approves
it. It pushes again whenever what it releases changes:

- the account's handle or display name, with `profile`;
- its primary verified email address, with `email`;
- the account being disabled, enabled, scheduled for deletion, restored or
  deleted;
- the account withdrawing your app's access, under **Connected apps**.

Your app receives only what the account approved, as in its ID tokens. Each user
has:

| Attribute | Value |
| --- | --- |
| `externalId` | the account's ID: the `sub` your app receives at sign-in |
| `userName` | the handle with `profile`, otherwise the account's ID |
| `displayName`, `name.formatted` | the display name, with `profile` |
| `emails` | the primary verified address, marked `primary`, with `email` |
| `active` | `false` once the account may no longer use your app |

Match users on `externalId`. `userName` changes when the handle does.

An account that may no longer use your app is deactivated or deleted, as
provisioning was set up. A user deactivated because the account withdrew its
approval keeps only its `externalId`, and its `userName` becomes the account's
ID. An account that is deleted is always
deleted from your app too.

Apps that SourceOrigin trusts, which never ask for approval, get no users.

## What your endpoint receives

Every request carries `Authorization: Bearer <token>` and
`Content-Type: application/scim+json`:

- `GET /Users?filter=externalId eq "<sub>"`, before Origin Auth creates a user,
  so it adopts the one your app already holds rather than create a second;
- `POST /Users` creates a user, and `PUT /Users/<id>` replaces one it adopts;
- `PATCH /Users/<id>` changes a user it created, with `replace` and `remove`
  operations;
- `DELETE /Users/<id>` deletes one.

Answer each with a `2xx` status. A `POST` answered with `409` is looked up again
and adopted. A user your app answers `404` for is created again while the account
may use your app, and forgotten otherwise.

## Check that it works

1. Sign in to your app with an account that hasn't used it yet, and approve it.
2. Your endpoint receives a `POST /Users` with the account's `externalId`,
   within a few seconds.
3. Remove the app's access under the account's **Connected apps**. Your
   endpoint receives a `PATCH` setting `active` to `false`, or a `DELETE`.

## Troubleshooting

- **Nothing arrives.** Check with the operator that provisioning is enabled. It
  pauses itself when your endpoint answers `401` or `403`, until they enable it
  again with a token that works.
- **A request arrives twice.** Origin Auth sends again until your endpoint
  answers, so a repeat can follow a timeout. Each one says what the user should
  be now, so applying it twice changes nothing.
- **Changes stop for a while.** Timeouts, `408`, `429` and `5xx` answers are
  retried with backoff, for up to three days. Other `4xx` answers end that
  change: the operator can push every account again with a sync.
