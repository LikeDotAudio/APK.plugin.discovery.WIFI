# Development ideas — PLUGIN.WIFI

These are directions that the code shows. They are not a plan. Plans live only in the root `roadmap.htm`.

- **One owner for changes.** All writes go through `src/nm.rs`. A host with another network manager needs one new module there, and reading does not change.
- **The bus is not a tape.** Device and network leaves are not retained. Presence decides when a thing is gone.
- **Records from leaves.** `radio_extra` and `network_extra` build the shared device record from the same leaves (ROAD-3437), so the two cannot disagree.
- **Errors reach the log topics.** Warnings go through `elog!` to `System/Log/<token>/<level>` (ROAD-3731).
- **Testable without hardware.** The netlink and beacon parsers are pure functions over bytes.
