---
name: test-change
description: >
  Test a change end to end on a piqueld preview, then hand the running preview
  to the user so they can try it too. Use after changing auth, the web
  frontends, the database, or infra/, before reporting the work as done, and
  whenever asked to test, verify, or QA a change.
---

# Test a change

Passing unit tests is not the same as working. Test the change where it will
run, against real PostgreSQL behind real HTTPS, then let the user try it.

## 1. Check locally first

Run only the checks for what changed: `just test -p <crate>`, `just rust lint`
or `just web lint`, and `just web check`. For changes to
a manifest in `infra/` or `infra/clickhouse/`, run `just infra check` (needs
Docker).
Fix failures before deploying: a preview build costs minutes.

## 2. Deploy a preview

Follow the `preview` skill: `just preview` in the background, then note the URLs
it prints. Below, `$auth` is its auth URL, `https://<slug>.dev.sourceorigin.dev`,
which serves the settings at `/settings`.

A change to sourceorigin.dev (`apps/sourceorigin`) or to the documentation needs
`just preview-site` instead, or too. Below, `$web` is its web URL, which serves
sourceorigin.dev's homepage and policies, and redirects every other path to
staging's auth, not to `$auth`.

## 3. Smoke-test the deployment

For a preview of auth:

```sh
curl -fsS "$auth/health/ready"
curl -fsS -o /dev/null -D - "$auth/settings"   # content-security-policy: default-src 'none'; ...; connect-src 'self'; ...
piquelctl preview logs sourceorigin-auth "$(git branch --show-current)" --tail 200
```

For a preview of sourceorigin.dev:

```sh
curl -fsS "$web/health"
curl -sSI "$web/settings?x=1"                  # 307, location: https://auth.staging.sourceorigin.dev/settings?x=1
piquelctl preview logs sourceorigin "$(git branch --show-current)" --tail 200
```

Look for errors and panics in the logs even when everything answers.

## 4. Exercise the change like a user

Plan the checks from the change itself: the flow it adds or fixes, its error
paths (bad input, expired or replayed links, missing permissions), and the
flows next to it that it could break. Signing up, signing in and loading
settings are always worth one pass.

- **Pages and layout:** open `$auth`, or `$auth/settings`, in T3 Code's preview
  browser (`preview_open`), and take screenshots of what changed.
- **Passkeys:** the preview browser cannot create passkeys. Drive Chromium
  with Playwright and its virtual authenticator instead, as
  `addPasskeys` in `tests/browser/helpers.ts` does (`WebAuthn.enable`, then
  `WebAuthn.addVirtualAuthenticator`). For a one-off check, run a script from
  the repository root so it resolves `@playwright/test`, e.g.
  `node --input-type=module -e "import { chromium } from '@playwright/test'; ..."`.
  Set `CHROMIUM_EXECUTABLE` (or `executablePath`) to a Chromium binary; on
  NixOS, `$(nix build --no-link --print-out-paths nixpkgs#chromium)/bin/chromium`.
- **APIs:** `curl` the auth API directly. State-changing requests need
  `origin: $auth`, `content-type: application/json` and `x-sourceorigin-csrf: 1`; any
  other origin is refused. A settings form's post needs only `origin: $auth`.
  Account endpoints and settings also need a session cookie, so those checks are
  usually simpler from Playwright.
- **Lasting coverage:** if the change deserves a regression test, add a focused
  spec to `tests/browser`. Several specs need the OIDC clients that
  `tests/browser/README.md` lists, which previews don't register. When consent
  or OIDC changes, run the suite as that README describes.

After fixing anything, run `just preview` again and repeat the checks the fix
could affect.

## 5. Hand it to the user

Leave the preview running and tell the user, in chat:

- the auth URL and its `/settings`, as links;
- that they work from any device on their tailnet, so they can register a real
  passkey from their phone or laptop, and that registration needs no
  invitation;
- what to try: concrete steps for the changed behaviour;
- what you verified and how, and what you could not (real devices, Google or
  GitHub sign-in, production-only configuration);
- that `just preview-delete`, or `just preview-site-delete`, removes the preview
  once they are done.

Report failures as failures, with the command and its output. Don't present a
partially working preview as done.
