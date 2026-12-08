# Usage statistics

SourceOrigin counts how Origin Auth is used, such as which kinds of passkeys
people sign in with, to see what works and what fails. The counts never say
who you are. You can leave yours out at any time.

## Before you start

You need to be [signed in](../account/signing-in.md). Only you can change this
setting, and it needs no passkey confirmation.

## What is counted

- Whether the passkey you sign in, confirm or undo a recovery with is synced
  between devices, as a password manager's or a phone's are, or kept on one
  device, as a security key's is, and how your browser can reach it: built in,
  on a phone, or over USB, NFC or Bluetooth.
- How far each sign-in to an app gets: whether the app sent you here or
  started a sign-in on its own page, each time you were sent to the sign-in or
  consent page, and whether the app got access or you declined. These are
  counted for the app, so its developer can see where people stop, on its
  [Insights](../apps/insights.md) tab, as approximate counts: each day's is
  moved by a small secret amount and rounded down to fives, so a day's few
  sign-ins don't show exactly. Signing in a device with a code counts the
  same way. An app checking in the background whether you are still signed in
  counts nothing.

Each count holds only that kind, and the day it happened, not the time. It
doesn't hold your account, your name, your email address or your IP address.
Counts are kept up to 13 months.

SourceOrigin also keeps service logs and counts that keep it running, such as
how long pages take and how many sign-ins fail. Among them, Origin Auth's
pages report from your browser how fast they loaded and the kind of any script
error they hit, such as `TypeError`, kept 30 days. A report names only which
page it was, not its address, and never the error's text. Those are part of
running the service, so this setting doesn't turn them off, but if your browser
sends Global Privacy Control, the pages send no reports. The
[privacy policy](https://sourceorigin.dev/privacy) lists everything kept, and
for how long.

## Leave usage statistics

1. In your settings, open **Your data**.
2. Under **Usage statistics**, turn off **Include my activity in usage
   statistics**.

![The Your data tab, with the Usage statistics switch on](../../images/account/data.png)

From then on, nothing you do while signed in is counted in usage statistics.
Turn the setting back on the same way. Each change is recorded in your
**Security history**, as "Usage statistics turned off" or "Usage statistics
turned on".

Before you sign in, SourceOrigin can't know it's you, so the first steps of a
sign-in to an app are counted unless your browser sends Global Privacy Control.
When you sign in a device with a code, the device's own request for that code
is counted whatever your settings say, since it comes from the device, not
from you.

## Global Privacy Control

If your browser sends [Global Privacy Control](https://globalprivacycontrol.org),
a setting some browsers and extensions offer to ask sites not to track you,
nothing you do in that browser is counted in usage statistics, whatever this
setting says, and Origin Auth's pages send no reports of how fast they loaded
or the script errors they hit.

## Check that it works

**Your data** shows the switch off, and your
[data download](export-your-data.md) gives when you left, as
`left_usage_statistics_at` in your profile.
