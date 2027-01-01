# Download your data

You can download everything SourceOrigin keeps about your account, in one JSON file,
from your settings.

## Before you start

You need one of your account's passkeys: downloading needs a
[passkey confirmation](../account/signing-in.md#passkey-confirmation). A passkey
added by a [recovery](recover-your-account.md#the-first-15-days) can't download
your data during its first 15 days.

## Download it

1. In your settings, open **Your data**.
2. Select **Download** in the **Download your data** row. The mark beside
   its title lists what the file holds.
3. If Origin Auth asks, confirm with your passkey.

![The Your data tab: one card, with a row to download your data and a row to delete your account](../../images/account/data.png)

Your browser saves a file named `sourceorigin-account-<handle>-<date>.json`. The
download is recorded in your **Security history**, as "Account data
downloaded".

## What the file holds

- your profile: account ID, handle, display name, when the account was
  created, and, while you're out of [usage statistics](usage-statistics.md),
  when you left them,
- your profile picture,
- every handle the account holds or held, with their dates,
- your confirmed project names and their project IDs,
- your email addresses, confirmed or not,
- your passkeys: their names, when they were added, last used and removed, and
  whether they sync between devices,
- the GitHub or Google accounts linked to it, and when each was linked and
  unlinked,
- the devices signed in to your account, with their IP addresses, the apps each
  signed in to, and, if you are an administrator, the admin dashboards signed in
  through each, and the browsers it knows, which sign in without a security
  alert,
- the apps you gave access to, with what each may read, and their access
  grants,
- the apps you registered in the developer console, deleted ones included,
- your [registration tokens](../apps/dynamic-registration.md#create-an-initial-access-token):
  their IDs and labels, when each was created, expires and was revoked, how many
  registrations it has left, and the names and client IDs of the apps registered
  with it, but never the token itself,
- the APIs you registered there, with their scopes and the apps you gave access
  to them,
- the recoveries support started for your account,
- your notifications, with which kinds you receive by email, and the
  announcements you received,
- every event recorded about your account, as stored: what your security
  history shows, and also failed sign-ins, passkey confirmations and sign-ins
  to apps, with the IP address and browser while they are kept, except for
  changes SourceOrigin support made,
- whether you are an administrator, and since when.

What you removed, such as a passkey or a signed-out device, is in the file
until it is deleted: see [how long it is kept](#how-long-it-is-kept).

## What it doesn't hold

- **Secrets.** It holds no passkey keys, no tokens and no recovery links.
- **When an administrator looked at your account.** Your security history
  doesn't show it either.
- **What apps keep.** Apps you signed in to keep their own records of you. Ask
  each app for its data.

Only you can download your data. SourceOrigin support can't download it for you.

## How long it is kept

Most of your data stays until you delete your account. What you no longer use
is deleted on its own:

- passkeys you removed, GitHub or Google accounts you unlinked, and account
  recoveries, 90 days after they end,
- [registration tokens](../apps/dynamic-registration.md#create-an-initial-access-token)
  you created, 90 days after they are revoked or expire,
- signed-out devices, within a day or two, or a month at most,
- browsers your account knows, once unused for 400 days,
- the IP address and browser of each security history entry, after 90 days,
- your notifications, and the record that you received an announcement, after
  a year.

## Troubleshooting

- **"Other downloads are being prepared. Try again in a minute."** Origin Auth
  prepares only a few downloads at once. Wait a minute, then select **Download**
  again.
- **The download fails partway.** The file is never saved incomplete. Select
  **Download** again.
