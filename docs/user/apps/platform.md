# Calling the SourceOrigin platform API

Use the platform API to check which Origin Account you signed in with
and how many repositories it can own.

## Before you start

Ask the operator of a platform-enabled installation for its API origin and
access to the `platform:read` scope for your [app](register-an-app.md).
The examples use `https://api.sourceorigin.dev` as the origin.

## Check your account

1. [Ask Origin Auth for an access token](apis.md#ask-for-a-token) with
   `resource=https://api.sourceorigin.dev/api` and scope `platform:read`.
   Sign in as a person. Tokens for the Origin repository API have a
   different audience.
2. Send the access token from your backend or directly from a native app
   or a [device signed in with a code](device-sign-in.md). If your browser
   app runs on a different origin, use your backend. The platform API
   doesn't allow cross-origin browser requests.

   ```console
   curl -H "Authorization: Bearer $ACCESS_TOKEN" https://api.sourceorigin.dev/api/v1/me
   ```

## Check that it works

The response has status `200` and looks like this.

```json
{
  "id": "0199a000-0000-7000-8000-000000000001",
  "url": "https://api.sourceorigin.dev/api/v1/me",
  "repository_limit": 3
}
```

The stable ID matches the signed-in account's `sub`. Use the
[account lookup](account-lookup.md) to show a handle. The URL always
refers to whoever calls it. The limit includes repositories you already own.

Get the OpenAPI document at `/api/v1/openapi.json` without signing in.
The [TypeScript response types](https://github.com/sourceorigin-dev/sourceorigin/blob/main/packages/sourceorigin/src/protocol.ts)
describe the same JSON.

## Troubleshooting

Read the JSON `code` and, for bearer errors, the `WWW-Authenticate` header.

| Status and code | What to check |
| --- | --- |
| `400 invalid_request` | Send a single Authorization header with a bearer token. |
| `401 unauthorized` | Use a current access token from the configured issuer for the exact platform resource. |
| `403 insufficient_scope` | Check the app's grant and request `platform:read` when signing in. |
| `403 account_required` | Sign in as a person. A client credentials token identifies only the app. |
| `404 not_found` or `405 method_not_allowed` | Check the path and method in the OpenAPI document. |
| `500 internal` or `503 unavailable` | Retry later. Contact the operator if the error persists. |
