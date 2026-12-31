# Signing in

Sign in to your Origin Account with a passkey, or with a GitHub or Google
account you linked, and sign a device without a browser in with a code. This
page also explains passkey confirmations, which sensitive changes ask for even
while you are signed in.

## Before you start

You need an Origin Account. If you don't have one yet, see
[creating an account](creating-an-account.md).

## Sign in with a passkey

1. Open `auth.sourceorigin.dev/login`. Opening your settings, or an app that signs
   in with Origin Auth, while signed out brings you here too.
2. Select **Sign in with a passkey**.
3. Your browser lists the passkeys it can use. Choose your account, then
   unlock the passkey with your fingerprint, face or PIN.

Origin Auth signs you in and goes on to where you were headed: the app, or your
settings. If you are already signed in, as when you select **Sign in** on
sourceorigin.dev, it goes there at once.

If your passkey is on a security key or another device, choose that option in
your browser's prompt.

To sign in to one account by name, as when this device keeps passkeys for
several, use its handle:

1. Select **Use a handle instead**.
2. Type your handle under **Handle**, then select **Sign in with a passkey**.
3. Choose a passkey of that account. A passkey of another account is refused.

## Sign in with GitHub or Google

Once you have [linked](sign-in-methods.md#link-github-or-google) GitHub or
Google to your account, select **GitHub** or **Google** on the sign-in page,
under **or continue with**, and sign in there.

An app can ask for a passkey sign-in. Its sign-in page then says **This
sign-in needs a passkey.** and offers no provider. If you are already signed
in, with GitHub or Google for example, the page asks you to **Confirm with your
passkey** instead: it offers your account's passkeys only, and you stay signed
in. Select **Sign out** beside **Not you?** to use another account.

## Sign in on a device with a code

Some apps run where there is no browser to sign in with, such as a command-line
tool or a TV. They show you a code instead, and you approve it from a browser
where you can sign in.

1. On your phone or computer, open the address the device shows,
   `auth.sourceorigin.dev/device`, and sign in if you aren't.
2. Type the code the device shows, such as `BDFG-HJKL`, and select
   **Continue**. A link or QR code from the device fills the code in for you.
3. Check the app's name and the code against your device, then select
   **Continue**. The page says **Your device is signed in**, and the device
   carries on within a few seconds.

![The device page asking to sign in to Notes on a device, with the code and the warning](../../images/apps/device-approval.png)

Only approve a code that your own device shows you. If someone sends you a code
or a link to this page, select **Cancel**: approving it would sign them in to
your account. Every approval sends you a [security alert](security-alerts.md),
so a code approved by mistake, or by someone using your browser, shows.

The device stays signed in while you use it at least every 30 days, for 365
days at most: then it shows you a new code. It appears in your
[devices](devices.md), named after its app, where you can sign it out.

## Sign out

In your settings, select **Sign out** at the bottom of the sidebar. This ends
your session in this browser, and the apps you used through it may sign you
out too.

An app that signs you out sends you to **Ready to sign out?**: select **Sign
out**, or **Keep my session** to stay signed in.

To sign out a device you don't have with you, use [devices](devices.md).

## Passkey confirmation

Some changes need you to have used your passkey in this browser within the last
five minutes, even though you are signed in:

- changing your handle,
- adding or removing a passkey,
- linking or unlinking GitHub or Google,
- adding an email address, choosing your primary address, or removing one,
- registering an app or an API in the developer console, or changing one,
- creating or revoking a
  [registration token](../apps/dynamic-registration.md#create-an-initial-access-token)
  there,
- downloading your data or deleting your account.

Signing in with a passkey counts. Signing in with GitHub or Google never does.

If you haven't used your passkey in the last five minutes, your browser asks
for it as soon as you select the change's button, which says **Waiting for
your passkey…** meanwhile. Once you unlock it, the change goes ahead. The
confirmation lasts five minutes from then, and only in this browser: using
SourceOrigin doesn't extend it.

A change that needs the confirmation keeps its button disabled, under **This
change needs your passkey: open this page in a browser that supports passkeys,
with scripts allowed.**, while your browser can't use passkeys on the page, as
when it runs no scripts.

Renaming a passkey, changing your display name or profile picture, signing out
devices and removing an app's access need no confirmation.

## Troubleshooting

- **"No active account has this handle."** Check the handle's spelling. It may
  have changed: you sign in with the handle the account has now.
- **"This passkey was removed from your account."** Use another of your
  passkeys.
- **"This passkey signs in to another account. Choose one for the account
  you're signing in to."** You signed in by handle and chose a passkey of
  another account. Choose one of that handle's passkeys, or sign in without a
  handle to use the account the passkey belongs to.
- **"You last confirmed this session with a passkey. Use your passkey to sign
  in again."** This browser's session was confirmed with a passkey, so signing
  in again with GitHub or Google would weaken it. Sign in with your passkey.
- **"The Origin Account linked to this provider account is disabled or has no
  passkey."** The account can't be signed in to. Write to
  [contact@sourceorigin.dev](mailto:contact@sourceorigin.dev).
- **The passkey button stays disabled.** Your browser can't use passkeys here.
  Open the page in a browser that supports them, with scripts allowed.
- **"This sign-in did not start in this browser, has expired or was already
  used. Please start again."** You came back from GitHub or Google in another
  browser, too late, or with a link you had used. Select **GitHub** or
  **Google** again.
- **A page says "Too many requests".** You, or others on your network, made many
  requests in a short time. Wait a minute, then select **Go to Origin Auth** or
  go back and try again.
- **A page says "Something went wrong".** Try again. If it keeps happening, write
  to [contact@sourceorigin.dev](mailto:contact@sourceorigin.dev) with the
  reference the page shows.
