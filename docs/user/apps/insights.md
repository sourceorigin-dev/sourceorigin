# Seeing how your app is used

Your app's **Insights** tab, in the developer console, shows how far people
get when they sign in to it, and the tokens it was issued, over its last 30
whole days. Use it to see where people stop, such as at the consent page.

![The Insights tab for the app Notes: how far its sign-ins got over 30 days, a bar per step from Requested to Denied, then the tokens it was issued per day](../../images/apps/app-insights.png)

## Before you start

- You need an app you [registered](register-an-app.md). Open it from **Your
  apps**, at `auth.sourceorigin.dev/developers`, then select its **Insights**
  tab.
- Of the developer console's users, only you see your app's insights, and only
  of your app.

## Read where sign-ins stop

**How far sign-ins get** counts each step of signing in to your app:

| Step | Counted when |
| --- | --- |
| **Requested** | Your app sent someone to sign in, started a sign-in on its own page, or a device running your app asked for a code. |
| **Sign-in page** | Someone was sent to the sign-in page. It can happen more than once in one sign-in; reloading the page counts nothing. |
| **Consent page** | Someone was sent to the consent page, or shown what a device asks after typing its code, which counts each time the code is looked up. |
| **Authorized** | The sign-in ended with your app getting its code, or someone approved a device. |
| **Denied** | The person declined. |

Each step after **Requested** shows its share of it. Fewer **Authorized**
than **Requested** means people stopped on the way, or left usage statistics
(below): the **Sign-in page** and **Consent page** counts
show where. A device that signs in with a code, through the
[device authorization grant](device-sign-in.md), never counts **Sign-in page**:
its person signs in before typing the code, when Origin Auth doesn't know the
app yet. A device that asked for a code nobody typed counts **Requested** only.
So does a device's sign-in by someone whose browser sends Global Privacy
Control, or who left usage statistics: the device's request for a code is
counted from the device, which names nobody.

The counts are of steps, not people: one person can reach a step more than
once. The tip beside **How far sign-ins get** sums up what follows. They are also approximate, so that a day's few sign-ins don't show
exactly: each day's count is moved by a small secret amount, then rounded down
to a multiple of 5, and the days are added up, shown as **About 25**. A step
whose every day rounded down to none shows as **Too few to show**. A day's
steps move together, so on any one day, a step reached less often never shows
more than one reached more often. Over 30 days, a count can be off by a few
tens: an app with 3 sign-ins in a month sees **Too few to show** about half the
time, and **About 5** or more otherwise. Sign-ins from a browser that sends
Global Privacy Control aren't counted, beyond a device's request for a code,
and neither is an app checking in the background, with `prompt=none`, whether
someone is still signed in. People who left
[usage statistics](../your-data/usage-statistics.md) count only until they
sign in, since Origin Auth can't know who they are before: a sign-in that
starts signed out counts **Requested** and **Sign-in page**, then nothing, so it
looks like one that stopped at the sign-in page.

## Read your tokens

**Tokens issued** charts, per day, the token responses your app received for a
person: **Sign-ins**, when it exchanged a sign-in's code or a device running it
redeemed its device code, and **Refreshes**, with a refresh token. The card
opens with each one's total over the 30 days. These counts exclude
[delegated access tokens](delegation.md).

An app that gets tokens for itself, with
[client credentials](service-tokens.md), also has **For your app itself**
below them, charting those per day as columns, on a scale of their own. It
stays while the 30 days hold any, after you turn **Client credentials** off.

Your app receives these itself, so they are exact, and they count everyone.
Hovering a day on a chart shows its numbers, and **Show as a table**, below
each chart, lists every day's.

## When counts change

Both cards cover whole days, in UTC. A day's counts show once it has ended
and its last sign-ins have been counted, by 02:00 UTC the next day, all at
once, never one sign-in at a time.

## Troubleshooting

- **Insights aren't available on this server.** The server you use doesn't
  read its analytics back. On SourceOrigin's own, it always does.
- **Insights couldn't be read just now.** The analytics database didn't
  answer. Your app still signs people in: try again in a minute.
- **Nothing to show yet.** Every step's days rounded down to none in the
  last 30 whole days.
