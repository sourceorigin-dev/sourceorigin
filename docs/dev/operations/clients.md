# OIDC clients

This page helps you register the apps that sign in with Origin Auth, change them,
rotate their secrets, and stop one that misbehaves, and register the APIs their
tokens are for.

Clients live in the database. A change applies to the next request on every
replica, without a restart or a deployment, and is recorded as an event
attributed to you. Manage them:

- **At the terminal**, with `auth-service client` (`just auth client` locally;
  in an environment, see
  [running auth-service commands](deploying.md#running-auth-service-commands)).
- **On the admin dashboard**, on the **Clients** page.

Accounts register clients for their own apps in the developer console, at
`/developers` on auth: see [registering an app](../../user/apps/register-an-app.md)
and [clients accounts register](#clients-accounts-register). Apps may also
register themselves: see [clients that register themselves](#clients-that-register-themselves).

## Register a client

At the terminal, a first-party app running in the browser:

```sh
auth-service client create blog --name Blog --trusted --reason "SourceOrigin's blog" \
    --redirect-uri https://blog.sourceorigin.dev/callback --post-logout-uri https://blog.sourceorigin.dev/
```

An app with a server, which keeps a secret and may refresh tokens:

```sh
auth-service client create notes --name Notes --confidential --reason "Notes app" \
    --redirect-uri https://notes.example/callback --scope openid --scope offline_access
```

A command-line tool, which signs users in with a code they approve on another
device, and stays signed in:

```sh
auth-service client create notes-cli --name "Notes CLI" --reason "Notes' command-line tool" \
    --scope openid --scope offline_access \
    --grant-type urn:ietf:params:oauth:grant-type:device_code --grant-type refresh_token
```

A worker, which calls an API as itself:

```sh
auth-service client create notes-worker --name "Notes worker" --confidential --reason "Notes' worker" \
    --grant-type client_credentials
auth-service resource grant notes-worker https://notes.sourceorigin.dev/api --scope notes:read --reason "Notes' worker"
```

A client with the authorization code grant lists at least one redirect URI.
The command-line tool and the worker have other grants only, so they list none.

For a confidential client, the command prints its secret once: store it in the
app's configuration straight away.

On the dashboard:

1. Open **Clients**, and select **Register a client**.
2. Fill in its **Client ID**, which never changes, its settings, and a
   **Reason**.
3. Select **Register**. The next page shows a confidential client's secret,
   once.

[Settings](#settings) explains each option.

## Change a client

```sh
auth-service client show notes     # its registration and its secrets' lifetimes
auth-service client update blog --add-redirect-uri https://blog.sourceorigin.dev/auth/callback --reason "New callback"
auth-service client update notes --backchannel-logout-uri https://notes.example/auth/backchannel-logout --reason "Logout"
```

`update` changes only what you give it. On the dashboard, open the client's
settings, change them, give a **Reason**, and select **Save changes**. Every
change to a client needs a reason, recorded with its event.

## Rotate a client's secret

1. Give the client a new secret:

   ```sh
   auth-service client rotate-secret notes --grace 24h --reason "Yearly rotation"
   ```

   On the dashboard, open the client and select **Rotate the secret**, choose
   how long **Earlier secrets keep working**, give a **Reason**, and select
   **Rotate secret**.
2. Store the new secret, printed once, in the app's configuration, and deploy
   the app.
3. Check with `auth-service client show notes` that the earlier secrets end
   when you expect.

The app's earlier secrets keep working for the grace period, 24 hours by
default and 30 days at most, so you can switch the app over without downtime.
`--grace 0`, or **Stop them now**, revokes them at once, and asks first: for a secret that
leaked, see [a leaked client secret](incidents.md#a-leaked-client-secret).

## Revoke a registration access token

A client that [registered itself](#clients-that-register-themselves) changes and
deletes its own registration with a registration access token. Revoke the token
when it leaked, or when the client shouldn't change itself any more:

```sh
auth-service client show c_k3v9q2m7x8r4t1w6y5z0
auth-service client revoke-registration-access c_k3v9q2m7x8r4t1w6y5z0 --reason "Token leaked"
```

`client show` says whether the client has a **Registration access token**.
Revoking it asks for confirmation. On the dashboard, the client's page shows the
same under **Registration**. To revoke the token, select **Revoke registration
access token** in the bar at the top of the page, give a **Reason**, and select
**Revoke the token**.

The client keeps working, with the same settings, secrets and tokens. It can't
get another registration access token, so from then on you or its owner change
its settings. A client without a token is refused, and nothing is recorded.

For a token that leaked, follow
[a leaked registration access token](incidents.md#a-leaked-registration-access-token).

## Disable, suspend or delete a client

- **Disable** stops the client signing users in, exchanging codes and
  refreshing tokens, at once. `client enable` undoes it.
- **Suspend** disables a client so that its owner can't enable it again until
  `client unsuspend`, which leaves it disabled. Use it for an account's client
  that breaks the rules, such as one impersonating another app. Its owner sees
  that it was suspended.
- **Delete** revokes the client's refresh tokens, removes its secrets and
  consents, and signs out the devices that signed in to it with a code. Its ID
  stays reserved forever, since tokens carry it as `aud`, and its name and URIs
  are erased.

> **Warning:** deleting a client can't be undone.

```sh
auth-service client disable notes --reason "Leaking tokens"
auth-service client suspend notes --reason "Phishing"
auth-service client delete notes --reason "Retired"
```

Each asks for confirmation. On the dashboard, open the client and select
**Disable**, **Suspend** or **Delete**.

## Apply a client a deployment manages

For a client that a deployment registers itself, run `client apply`, with the
same options as `create`, from a deployment job:

```sh
auth-service client apply blog --name Blog --confidential \
    --redirect-uri https://blog.sourceorigin.dev/callback --secret file:///run/secrets/blog-client-secret \
    --reason "Deployment"
```

It registers the client, or updates what differs, and records nothing when
nothing does, so the job can run on every deployment. Its secret comes from the
deployment, through `--secret file://<path>` or `env://<name>`: 32 random bytes
in unpadded base64url, never printed. The client's other secrets keep working
for `--grace` at most, 1 hour by default, while the deployment rolls out;
`--grace 0` revokes them. Only the terminal applies clients, since only it takes
a secret. Like `create`, it gives a client the defaults of its kind for the
scopes and grant types it doesn't name, so a confidential client applied
without `--scope` or `--grant-type` gets `offline_access` and refresh tokens. To
keep them off, name its scopes and pass `--grant-type authorization_code`.

No deployment of SourceOrigin needs a client: the admin dashboard signs
administrators in itself (see [the admin dashboard](administration.md#how-the-dashboard-signs-administrators-in)).

## Approve an origin for passkey sign-in

A trusted client's own pages may sign users in with their passkeys, without
sending them to auth's pages, from origins you approve:

```sh
auth-service client origin add blog https://blog.sourceorigin.dev --reason "Blog sign-in"
auth-service client origin list
auth-service client origin remove blog https://blog.sourceorigin.dev --reason "Blog moved"
```

The client must be trusted, with a redirect URI on the origin. Approved origins
may span 5 domains at most, across every client, as browsers honour no more. On the
dashboard, open the client and select the plus, **Add approved origin**, beside
**Passkey sign-in**. See [passkey sign-in on your own pages](../../user/apps/passkey-sign-in.md).

## Settings

- **Kind.** Clients are public by default, and authenticate with PKCE alone
  (`none`). Confidential clients (`--confidential`) use `client_secret_basic`
  with a secret auth generates. Public clients must send S256 PKCE; confidential
  clients may leave it out, and a challenge they send is enforced.
- **Redirect URIs** must match exactly, except that a public client's HTTP
  loopback IP redirect URI matches on any port (RFC 8252 §7.3). They use HTTPS,
  HTTP on a loopback IP for native apps, or, for a public client only, a
  private-use scheme named after a reversed domain with no host, such as
  `com.example.notes:/callback` (RFC 8252 §7.1). They hold no credentials or
  fragment. Write them as URL parsing normalizes them: `https://app.example/`,
  not `https://APP.example`. The origins of an enabled public client's HTTP(S)
  redirect URIs may call the token, revocation and userinfo endpoints from a
  browser; a private-use scheme has no origin.
- **Scopes** are those of Origin Auth's own the client may request: `openid`,
  `profile`, `email` and `offline_access`. They default to the first three, and
  `offline_access` for a confidential client, which the SDKs' login routes
  always request. An API's scopes aren't a client setting: the client gets them
  with its [access to the API](#apis).
- **Grant types** (`--grant-type`, once per grant) are the grants the client
  may use at the token endpoint, which RFC 7591 calls its `grant_types`:
  `authorization_code`, `refresh_token`,
  `urn:ietf:params:oauth:grant-type:device_code`, `client_credentials` and
  `urn:ietf:params:oauth:grant-type:token-exchange` ([delegation](#delegation)). A client starts an
  authorization and redeems its code only with `authorization_code`. With
  `refresh_token`, it receives refresh tokens when it also requests
  `offline_access`. With the device grant, it signs devices without a browser
  in ([signing in on a device](../../user/apps/device-sign-in.md)). With
  `client_credentials`, a confidential client gets tokens for itself, with no
  user, for the [APIs](#apis) it has access to
  ([calling an API as your app](../../user/apps/service-tokens.md)); a public
  client is refused it. A public
  client defaults to `authorization_code` alone, and a confidential one to
  both. Naming any replaces the list, so name every grant the client keeps.
  The dashboard's and the developer console's forms start with the same
  defaults for the kind chosen.
- **Trusted** (`--trusted`) skips the consent screen. It is for first-party
  clients only, so a client an account owns can't have it, and one that
  registered itself needs its
  [registration access token revoked first](#trust-a-client-that-registered-itself-or-give-it-a-reserved-name).
  Trusting a public
  client with a private-use scheme or an HTTP loopback redirect URI, even one
  with a port, which it matches on any port, lets any app on the device that
  claims them get its codes without asking (RFC 8252 §8.6).
- **Pushed requests** (`--require-par`) make the client push its authorization
  requests, so none of their parameters travel through the browser.
  `update --no-require-par` lifts it.
- **Back-channel logout** (`--backchannel-logout-uri`) is where auth posts a
  logout token when a session the client holds tokens from ends: see
  [back-channel logout](../../user/apps/back-channel-logout.md). It uses HTTPS,
  and an IP address host must be public. A name is checked when auth delivers,
  since what it resolves to can change. A deleted client is sent none.

## APIs

An API that access tokens are issued for is a resource: an identifier, which
its tokens carry as `aud`, the scopes it defines, and the clients it admits.
A client names it in the `resource` parameter of its request (RFC 8707).
Accounts register their own in the developer console: see
[registering an API](../../user/apps/apis.md). You register SourceOrigin's own,
and see and change every one.

Register an API, define a scope, and let a client request it:

```sh
auth-service resource create https://notes.sourceorigin.dev/api --name "Notes API" --reason "Notes' API"
auth-service resource scope add https://notes.sourceorigin.dev/api notes:read \
    --description "Read your notes" --reason "Notes' API"
auth-service resource grant notes https://notes.sourceorigin.dev/api --scope notes:read --reason "Notes' own app"
```

The identifier is an `https` URI without query or fragment, written as the API
compares it. It can't change later. `grant` replaces the scopes the client could
request before, so name every scope it keeps.

On the dashboard:

1. Open **Resources**, and select **Register a resource**.
2. Fill in its **Identifier**, its **Name** and a **Reason**, and select
   **Register**.
3. Open the resource. Select the **+** of **Scopes** to define each scope,
   then the **+** of **Clients with access** to grant each client access.

See what is registered, and change it:

```sh
auth-service resource list
auth-service resource show https://notes.sourceorigin.dev/api    # its scopes, and the clients it admits
auth-service resource rename https://notes.sourceorigin.dev/api --name Notes --reason "Renamed"
auth-service resource scope remove https://notes.sourceorigin.dev/api notes:read --reason "Unused"
auth-service resource revoke notes https://notes.sourceorigin.dev/api --reason "Retired"
```

On the dashboard, the pencil and the bin beside the resource's name rename and
delete it, and the bin beside each scope and client removes the scope or revokes
the client's access.

Both name who manages a resource by the account's handle, and a client by its
name. The dashboard links each to its page. In the terminal's tables, a client's
ID follows its name, for the commands that take it. With `--json`, `owner` and
`client` each hold an `id` and a `name`.

- **Removing a scope** takes it from what every client may request. A refresh
  token that holds it is refused at its next use.
- **Revoking a client's access** ends its refresh tokens and consents for the API.

> **Warning:** deleting a resource can't be undone. No client gets tokens for
> it any more, every refresh token for it is revoked, and users' consents to it
> are removed.

```sh
auth-service resource delete https://notes.sourceorigin.dev/api --reason "Retired"
```

It asks for confirmation. On the dashboard, open the resource and select
**Delete**.

An account can have 10 resources, each with 32 scopes at most, and can't name
one after a reserved brand. Purging an account deletes its resources.

## Delegation

Keep SourceOrigin and Origin as separate resources. For example, after
registering the APIs and defining their scopes, run the following as an
operator to allow one review operation.

```sh
auth-service client create platform-api --name "SourceOrigin API" --confidential \
    --grant-type urn:ietf:params:oauth:grant-type:token-exchange --reason "Submit reviews"
auth-service resource bind https://api.sourceorigin.dev/ platform-api --reason "Identify SourceOrigin"
auth-service resource delegate https://api.sourceorigin.dev/ reviews:submit \
    https://origin.sourceorigin.dev/ statements:review --reason "Submit reviews"
auth-service resource show https://origin.sourceorigin.dev/
```

Save the client secret when printed. The source resource and its client must
have the same owner. Setting a client also allows it to inspect tokens issued
for that resource. Use `resource bind <identifier> --clear` to remove it.
Repeat `resource delegate` with `--revoke` to remove a mapping.

A mapping between resources with different owners is the target owner's offer
until the source resource's owner accepts it. Until then, exchange and consent
pages ignore it. Mappings between resources of one owner, operators' included,
count at once. For
example, when an account's Statements API offers SourceOrigin its scope, accept
the offer for the source, or decline it to remove it:

```sh
auth-service resource answer https://api.sourceorigin.dev/ reviews:submit \
    https://statements.example/api statements:review --reason "The owner asked"
```

Add `--decline` to decline it. `resource show` lists each resource's incoming
and outgoing delegations, each with the other resource's owner and whether it
was accepted. The owner is an account's handle, or `operator` for a resource no
account owns, whose `owner_handle` is `null` with `--json`.
`resource scope sensitivity <identifier> <scope> true` blocks exchange into a
scope, and `false` lets existing mappings grant it again. Supply `--reason`
on each change.

In **Resources** on the dashboard, open the source and choose **Set the API
client**. On the target, use **Add a delegation** to add a mapping, and
**Revoke this delegation** beside one to end it. On the source, **Other APIs it
may call** lists the mappings other resources offer it, each with **Accept** and
**Decline this delegation**. Both lists, and the pages confirming a change to a
delegation, say who manages the other resource and what the delegation allows, in
the scopes' own descriptions. **Managed by** is the account's handle, which links
its page, or **Operators**.
Names and descriptions people wrote are quoted. Beside each scope,
**Mark sensitive** and **Clear sensitivity** change whether exchange can grant
it. Each change needs a reason.
Account owners can
[manage delegation in the developer console](../../user/apps/delegation.md).

## Secrets

`create` and `rotate-secret` print a secret once, and auth stores only its
SHA-256 digest. Secrets start with `socs_`, so secret scanners can recognize
them.

## Clients accounts register

Auth generates the IDs of the clients accounts register in the developer
console. They are never trusted. Their names can't contain SourceOrigin's or
another well-known brand (`RESERVED_BRANDS` in `sourceorigin_common::clients`), or a
look-alike: `sourceorigin_common::similarity` reads digits such as `0` as letters,
and letters of other scripts, such as a Cyrillic `о`, as the Latin ones they look
like. An account can have 10, and register 20 a day.

Operators and administrators keep to the same two limits: `client update`,
`client apply` and the dashboard refuse to trust a client an account owns, or to
give it such a name, and say why.

If a client already breaks a limit, they refuse any other change to its settings
until the change fixes that too. You can still disable, suspend or delete it. To
fix it:

- **Trust:** pass `--untrusted` to `client update`, leave `--trusted` out of
  `client apply`, or turn off **Trusted** on the dashboard. The owner's own next
  save ends the trust too.
- **Name:** give it another one, with `--name` or as its **App name** on the
  dashboard.

They never appear in other accounts' consoles, while `client list` and the
dashboard show every client. Owners can disable, enable and delete their
clients, rotate their secrets and revoke their registration access tokens.
Deleting a client, from either side, disables it, revokes its refresh tokens and
removes its secrets and consents.

## Clients that register themselves

An app can register itself, with an initial access token or, where
[open registration](#open-registration) is on, without one. On the dashboard,
the **Clients** list marks it **Registered itself**. Its page says **Itself**
under **Registered by** and links the registration token it used, until cleanup
deletes the token. **Managed by** names the account that owns the token, or says
**No account**.

`auth-service client list` and `client show` print the same: `Itself` under
**Registered by**, and under **Owner** the account's handle, or a dash when no
account owns the client.
`client show` adds the token's ID under **Registration token**. With `--json`,
the fields are `created_via`, which is `registration` for these clients,
`registration_token_id`, and `owner`, an `id` and a `name`, for a client an
account owns.

### Initial access tokens

On the dashboard, open **Registration tokens** to see each token, its owner,
expiry, remaining uses and registered clients. Select a client's name to
open its overview. You can still open a deleted client's overview by
selecting **Deleted client**. Select the owner's handle to open their
account. **Operator** means the token has no account owner.
Only **Active** tokens can register clients. **Used up** means the last
allowed registration succeeded.

![Registration tokens with their owners and status](../../images/admin/registration-tokens.png)

**Create token** issues an operator token. Enter a label, lifetime, maximum
number of registrations and a reason. Leave the maximum blank for unlimited
uses. Save the token when it appears. **Revoke** on a row stops
new registrations once you give a reason. Existing clients keep working.

![Creating a registration token on the dashboard](../../images/admin/registration-token.png)

Use the CLI to assign a token to an account. Leave out `--owner` to issue
an operator token whose clients have no owner. An account's clients appear
in its console and count against its limits. Omit `--uses` for unlimited
registrations until expiry. The longest lifetime is 90 days. When an account
owns the token, its history shows the reason you give for creating or
revoking it.

```sh
auth-service registration-token create --owner alice --label "Notes" --expires 7d --uses 1 --reason "Provision Notes"
auth-service registration-token list --owner alice
auth-service registration-token revoke "$id" --reason "Installer retired"
```

An account can have 10 usable tokens, whether it creates them in the console
or you create them with `--owner`. A revoked, expired or used-up token doesn't
count. An account with more keeps them all, and can get another once fewer
than 10 are usable. Operator tokens have no limit.

Only creation shows the `pqit_` token. Pass it privately to the app that
will register. Expired, exhausted and revoked tokens remain in the list until
cleanup deletes them, 90 days after they are revoked or expire, whichever
comes first. For an exhausted token, that is 90 days after its expiry, unless
you revoke it earlier from the CLI. Clients registered with a deleted token keep
working. Purging an account deletes its tokens.

### Open registration

With `AUTH_OPEN_REGISTRATION=true`, any app may register itself at
`/oauth/register`, without a token: see
[letting an app register itself](../../user/apps/dynamic-registration.md). It is
off by default, and in staging and production. Turn it on only for a client
that supports nothing but dynamic registration.

An openly registered client has no owner. Origin Auth generates its ID and
applies the same [name restrictions](#clients-accounts-register) as for
clients registered in the developer console. `client show` and the dashboard
show its **Registration policy** as `open`.

- It stays public and untrusted and uses only the authorization code grant.
- It requests only `openid`, `profile` and `email` and never gets refresh tokens.
- `resource grant` refuses to grant it access to an API.
- The consent page marks it **Unverified app**.

These limits hold for every change, your own included. Lift them to change
anything else. At the terminal:

```sh
auth-service client update c_k3v9q2m7x8r4t1w6y5z0 --registration-policy standard     --reason "Notes CLI is ours"
```

On the dashboard, open the client's **Settings**, select
**Lift open registration limits**, give a reason, and select **Save changes**.

The client manages its own registration with its registration access token,
which starts with `sorat_`. Origin Auth stores only its SHA-256 digest.
Reads leave the token unchanged. A successful `PUT` replaces it.
You can disable, suspend or delete the client without its token, and
[revoke the token](#revoke-a-registration-access-token).

Cleanup deletes an openly registered client after 30 days without a token
grant. It counts from registration until the first grant. Lifting the limits
stops expiry. Setting an operator-created client’s policy to `open` does not
enrol it in cleanup.

### Trust a client that registered itself, or give it a reserved name

A client that holds a registration access token can't be trusted, because its
own next update would end the trust. Nor can it have a
[reserved name](#clients-accounts-register), such as "Google Notes", because its
own next update would replace the name or be refused. `client update`,
`client apply` and the dashboard refuse both and say so. The dashboard keeps what
you typed. Only a client without an owner can have either.

1. [Revoke its registration access token](#revoke-a-registration-access-token).
   Until then, the client can still change its settings.
2. Check the client's redirect URIs and other settings, which it chose itself.
3. Make the change you came for:

   - **Trust the client.** For an openly registered one, lift its limits in the
     same change:

     ```sh
     auth-service client update c_k3v9q2m7x8r4t1w6y5z0 --trusted --registration-policy standard --reason "Notes CLI is ours"
     ```

     On the dashboard, open the client's **Settings**, turn on **Trusted** and, for
     an openly registered client, **Lift open registration limits**. Give a reason
     and select **Save changes**.
   - **Give it a reserved name.** It needs neither trust nor its limits lifted:

     ```sh
     auth-service client update c_k3v9q2m7x8r4t1w6y5z0 --name "SourceOrigin Notes" --reason "Notes CLI is ours"
     ```

     On the dashboard, open the client's **Settings**, change its **App name**,
     give a reason and select **Save changes**.

If a client already is trusted or has a reserved name, and still holds its token,
any other change to its settings is refused until you revoke the token, or end
the trust with `--untrusted` or give it another name. You can still disable,
suspend or delete it. The client's own updates end the trust. They work only with
a name that isn't reserved, which replaces the reserved one.
