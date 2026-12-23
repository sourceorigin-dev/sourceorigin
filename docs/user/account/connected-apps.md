# Connected apps

The **Connected apps** tab of your settings, at `auth.sourceorigin.dev/settings/apps`,
lists the apps you signed in to with Origin Auth that keep access to your account,
and what each can see. Remove any you no longer use.

## Before you start

You need to be [signed in](signing-in.md). Removing an app's access needs no
passkey confirmation.

## How an app gets access

The first time an app signs you in, Origin Auth asks **Continue to** the app, names
the site it sends you back to, and lists what the app will receive:

- **Your account identifier**,
- **Your username, display name and profile picture**: your
  [profile](profile.md),
- **Your verified email address**: your
  [primary address](email-addresses.md#what-apps-receive),
- **Access your account while you’re away**, for an app that keeps working
  when you aren't using it.

An app that works with another service says so next: **will use** the service's
name **as you**, with what the app may do there, such as **Read your notes**,
and the service's address. The service's owner wrote those descriptions. If that
service can pass your access on, another card says it **can also use other APIs
as you**, naming each one and what it allows there.

An app never sees your passkeys and can't change your account. Origin Auth
marks apps under [open registration limits](../apps/dynamic-registration.md#limits-of-open-registration)
as **Unverified app**. Apps registered by an Origin Account also carry this
warning, along with the account's handle.
SourceOrigin hasn't checked who runs these apps. Continue only if you trust
the app.

![The consent page for an app called Notes, listing what it will receive](../../images/apps/consent.png)

Select **Continue** to allow it, or **Cancel** to refuse. Once you allow it,
the app doesn't ask again unless it asks for more. Each time you allow an app,
you get a [security alert](security-alerts.md), so access given by someone
using your browser shows. To sign in to the app with
another account, select **Not you? Switch account**.

Apps that SourceOrigin makes don't ask: they are marked **Made by SourceOrigin**.

## Read the list

Each app shows what it **Sees**, each service it **Uses** with what it may do
there, and whether it **Can use your account while you’re away** or **Can use
your account only while you’re signed in to it**.

A service may be able to call another service for you, which may in turn call
a third. The list names each of them and what it may do there, such as
**Through Reviews API, can use Statements API: Review your statements**.
[Security history](security-history.md) shows each time a service did, such as
**Reviews API used Statements API as you**. Removing the original app stops new
exchanges and makes earlier tokens inactive when a service checks with Origin
Auth.

## Remove an app's access

1. Select **Remove access** beside the app.
2. Select **Remove access** again to confirm.

The page says **The app no longer has access to your account.** The app can
no longer refresh its access, and needs your approval again before it signs
you in. Access it already has can last up to 5 minutes.

An app made by SourceOrigin gets its access back, without asking, the next time you
sign in to it.

Removing an app's access signs out the devices you signed in to it with a
code, and stops a code you approved that its device hasn't used yet. It
doesn't sign out your browsers: other apps share them. To sign a browser out,
see [devices](devices.md).

## Check that it works

The app no longer shows under **Connected apps**, and your
[security history](security-history.md) lists **App access withdrawn**.
