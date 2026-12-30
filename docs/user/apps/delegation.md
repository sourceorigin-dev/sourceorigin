# Calling another API for a user

When your API needs another service to act for the person who called it,
exchange the incoming access token for one addressed to that service.
The person stays the subject of the call. The token also identifies your API.

## Before you start

[Register each API](apis.md) separately. In this guide's example, Reviews API
accepts tokens for `https://reviews.example/api` and calls Statements API at
`https://statements.example/api`. Each API checks its own audience.

The app that signed the user in needs direct access to the first API.
The first API needs a confidential client of its own. Its owner must also
manage that client. Keep its secret on the server.

## Connect the APIs

1. In the first API's [app settings](app-settings.md), enable **Token exchange**
   under **Grant types**.
2. Open **Your APIs** in the developer console. On the first API's page, choose
   **Set the API client** under **Token exchange**. Enter the **API client ID**
   and select **Save API client**.
3. Have the other API's owner open its page and select **Add a delegation**.
   Enter the first API's identifier in **Source API identifier**.
4. Enter the **Required source scope**, such as `reviews:submit`, and the
   **Scope to grant here**, such as `statements:review`. Both scopes must
   already exist on their respective APIs. Select **Allow delegation**.
5. On the first API's page, find the offer under **Other APIs it may call**,
   marked **Waiting for your answer**. Check who manages the other API and what
   the offer allows, then select **Accept**. When one account manages both APIs,
   the delegation counts at once and needs no answer.

   ![Reviews API's Other APIs it may call: Statements API, managed by @bob, would let Reviews API review statements for people who let an app submit reviews, if you accept, with Accept and Decline delegation](../../images/apps/delegation-offer.png)

**Managed by** says who manages the other API:

- a handle, such as **@bob**, for another person's API
- **You** for one of your own
- **Operators** for one that Origin Auth's operators manage
- **An account** for one whose owner has no handle

What is in quotation marks, such as the API's name and what its scopes allow,
is its owner's words, which Origin Auth doesn't check. So look at who manages
the API and at its identifier before you accept.

The offer also says whether your API will be allowed to use the permission. If
the other API marked its scope sensitive, it won't be, even if you accept.

Until the first API's owner accepts it, a delegation does nothing: exchange
refuses its scope, and consent pages don't show it. So the owner of another API
can't make your API act for users at theirs without your agreement. Once you
accept, your app's consent page also shows any API that theirs can use in turn. To refuse an offer, select **Decline delegation**.

The other API's page lists the delegation under **Token exchange**, with who
manages the first API and the same description of what it allows. Until that
person accepts it, it is marked as waiting for them, such as **Waiting for
@alice to accept**:

![Statements API's page: statements:delete marked sensitive, and under Token exchange a delegation from Reviews API, managed by @alice, which can review statements for people who let an app submit reviews](../../images/apps/delegation.png)

Each mapping permits one scope. Even APIs you own together need a mapping.
The target can also set its own API client to check tokens live or to call a
third API. Operators and administrators can
[configure the same permissions](../../dev/operations/clients.md#delegation).

## Request the downstream token

First [validate the incoming token](protect-an-api.md) for your API and check
the permissions your operation requires. On your server, use the SDK client
configured with your API's client ID and secret. Pass the original bearer
value, without the `Bearer ` prefix. A client that only exchanges or inspects
tokens needs no callback URL.

In Rust, `incoming` is a `BearerToken`.

```rust,ignore
let client = issuer.api_client(client_id, client_secret.into());
let target = sourceorigin_auth::Resource::new("https://statements.example/api")?;
let scopes = "statements:review".parse()?;
let issued = client.exchange_token(&incoming, &target, Some(&scopes)).await?;
let response = http.post(review_url).bearer_auth(issued.access_token.expose()).send().await?;
```

In TypeScript, `incoming` is a string.

```ts
const client = issuer.client({ clientId, clientSecret });
const issued = await client.exchangeToken(incoming, 'https://statements.example/api', [
  'statements:review'
]);
const response = await fetch(reviewUrl, {
  method: 'POST',
  headers: { authorization: `Bearer ${issued.accessToken}` }
});
```

Omit the scope list (`None` in Rust) to receive every permitted scope.
Send the returned token only to the target. It expires no later than the
incoming token or its session. Exchange issues no refresh token or ID token.

## Check that it works

The target validates its audience and scopes. The user's account ID stays in
`sub`, and `act.sub` names the first API's client. Authorize the operation
for that user under the target's own rules. A scope alone does not grant
access to a particular repository.

For a live check after validation, call `client.is_active(&token).await?` in
Rust or `await client.isActive(token)` in TypeScript with the target's client.
Refuse the request if the check fails.

People see what a delegation allows before they approve an app that uses your
API. The consent page names each other API and describes its scopes, as their
owners did:

![The consent page of Reviews: Reviews will use Reviews API as you to submit reviews, and Reviews API can also use other APIs as you, with Statements API to review your statements](../../images/apps/delegation-consent.png)

[Connected apps](../account/connected-apps.md) shows the same, and
[security history](../account/security-history.md) shows each exchange, such as
"Reviews API used Statements API as you".

## End access

- On the receiving API, select **Revoke delegation** beside a mapping.
  Removing either scope also removes the mapping.
- On the first API, select **Remove delegation** beside it under **Other APIs it
  may call**. The other API's owner must offer it again before it counts.
- Choose **Mark sensitive** beside a target scope to exclude it from exchange.
  **Clear sensitivity** lets existing mappings grant it again.
- On the source API, clear **API client ID** and save to stop that client
  representing this API. You can also disable **Token exchange** for the app.

Policy changes affect new exchanges. A token already issued can work until
it expires, at most 5 minutes, even when the first API narrows the original
app's scopes. Withdrawing the original app's access ends live authorization
even if the user later approves the app again.

## Troubleshooting

| Error | What to check |
| --- | --- |
| `invalid_client` or `unauthorized_client` | Authenticate the source API's confidential client and enable **Token exchange** on it. |
| `invalid_grant` | Use a current user access token for the source API. Check the API client binding, session and original app access. |
| `invalid_scope` | Check the scopes on the actual incoming token, the target's incoming mappings and sensitive flags, and that the first API's owner accepted each mapping. At least one scope must remain. |
| `invalid_target` | Name another registered API by its exact identifier, including the path. |
| `invalid_request` | Check the [exchange parameters](../reference/oidc.md#token-exchange) and the limit of three actors. |
