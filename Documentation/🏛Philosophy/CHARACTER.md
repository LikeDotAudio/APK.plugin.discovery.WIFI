# Character — PLUGIN.WIFI

## What it cares about
It reads the kernel itself. It does not guess. It says why it cannot do something. It never repeats a password.

## Its voice
> WHY NOT nl80211 CONNECT. Associating with nl80211 alone leaves the 4-way
> handshake, DHCP and the routing table to no one
> — `SRC/src/nm.rs:13`

> A REPLY NEVER HANGS THE AGENT.
> — `SRC/src/netlink.rs:14`

> IDENTITY IS A MAC. A radio is its permanent MAC
> — `SRC/src/survey.rs:10`

> A retained request is a replay, never an order.
> — `SRC/src/lib.rs:224`

> Discovered, not
> identified — a beacon is a claim, not a confirmation.
> — `SRC/src/publish.rs:313`

Its log lines start with `[WIFI]`, such as `radio <mac> left` (`SRC/src/lib.rs:325`).

## Odd choices
- It writes generic netlink by hand, to keep the lockfile small.
- Networks sit under `Network/`, so that a hundred access points do not raise a hundred panels.
- The container runs as root with one capability, because polkit refuses a user with no session.
- The record that presence keeps leaves out signal strength, so that it does not change on every pass.
