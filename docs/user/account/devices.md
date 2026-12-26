# Devices

The **Devices** tab of your settings, at `auth.sourceorigin.dev/settings/sessions`,
lists every browser signed in to your account, and every device you signed in
to an app with a code. Use it to sign out a device you lost, sold or no longer
use.

![The devices settings, listing this device and another signed-in browser with a Sign out button](../../images/account/devices.png)

## Before you start

You need to be [signed in](signing-in.md). Signing devices out needs no
passkey confirmation.

## Read the list

Each device shows:

- its browser and system, such as **Firefox on Windows**, marked **This
  device** for the browser you are using. A device you
  [signed in with a code](signing-in.md#sign-in-on-a-device-with-a-code) is
  named after its app instead, such as **Notes on a device**. A passkey sign-in
  on an app's own page has a row of its own, named after its browser,
- how it signed in: **Passkey**, **Social sign-in**, or both. A device signed
  in with a code shows how the browser that approved it had signed in,
- the network address of its last activity, and when that was, such as
  **Active 2 hours ago**,
- the day it signed in,
- if you are an administrator, a line for each admin dashboard signed in
  through it, such as **Admin dashboard · Active now**.

A browser stays signed in for 30 days at most, then signs in again. A device
you signed in [with a code](signing-in.md#sign-in-on-a-device-with-a-code)
stays signed in while you use it at least every 30 days, for 365 days at most.
The admin
dashboard signs out after 30 minutes without use, and 12 hours after you signed
in to it. Signing a device out signs its admin dashboard out too.

## Sign out a device

Select **Sign out** beside the device. The page says **The device was signed
out.**

Signing a device out also ends the access of the apps you signed in to through
it: they can't refresh it, and those that listen for it are told to sign you
out. An app's access token keeps working until it expires, within five minutes,
and an app that keeps its own session may keep you signed in until it next
checks with Origin Auth.

A device signed in with a code has a session of its own: signing it out leaves
the browser that approved it signed in, and signing that browser out leaves the
device signed in.

To sign out everywhere but here, select **Sign out of all other devices** at
the top of the page. The page says **Your other devices were signed out.**

To sign out the device you are using, select **Sign out** at the bottom of the
sidebar. See [signing in](signing-in.md#sign-out).

## Known browsers

Below the signed-in devices, **Known browsers** lists every browser that signed
in to your account within the last 400 days, signed in now or not, with when it
first and last signed in. A sign-in from any other browser sends you a
[security alert](security-alerts.md). Signing out keeps a browser known; a
private window, or clearing the browser's cookies, makes it new again. You
can't remove a known browser yourself: it's forgotten once it goes 400 days
without signing in.

## If you don't recognize a device

1. Sign it out.
2. Open your [security history](security-history.md) to see what it did, and
   report anything that wasn't you.

Removing a passkey or unlinking GitHub or Google also signs out every other
device, so a device that used it can't stay signed in. See
[sign-in methods](sign-in-methods.md).

## Check that it works

After you sign a device out, it no longer shows under **Signed-in devices**,
and your [security history](security-history.md) lists **Signed out from your
devices list**.
