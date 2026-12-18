# The `vipera` branch

This fork of [longbridge/gpui-kit](https://github.com/longbridge/gpui-kit) carries the gpui-kit that Vipera builds on. Vipera is a
native remote-control app for qBittorrent on macOS, Windows and Linux, written in Rust on
[GPUI](https://github.com/zed-industries/gpui) and gpui-kit. Vipera itself is closed source for now; this fork, and every patch
on it, is public.

## Branches

| Branch | What it is |
|---|---|
| `main` | A mirror of upstream `main`. Never force-pushed, never patched. |
| `vipera` | One pinned upstream commit, plus our patches on top, one commit per issue. Vipera builds from a commit on this branch. |
| `pr/<topic>` | One branch per upstream pull request, cut from upstream `main`. |

## What `vipera` carries

The base is upstream `main` at `509b2d7e` (2026-12-27, "chart: Introduce `RadialBarChart`", #5204), taken at the second re-sync:
no release after `v1.1.0` holds our merged menu fixes (#5174, #5175, #5176 and #5177) yet. Vipera builds on Zed's GPUI `main`,
not on the 0.3.0 release the kit pins, through the `vipera` branch of [Metalnib/gpui](https://github.com/Metalnib/gpui). That
fork's base did not move at this re-sync: it stays at zed-industries/gpui `a923622d` until GPUI has a published release without
the `async-task` git source and the kit has been ported to it. On top of the kit base, in this order:

1. `build(kit): build on Zed GPUI main through Metalnib/gpui`.
   - The workspace's `[patch.crates-io]` points the GPUI crates the kit names at that fork, by commit. GPUI `main` still declares
     0.3.0, so the kit's `gpui =0.3.0` requirement stays as published. An app that uses the kit patches the same crates itself;
     Cargo ignores a dependency's `[patch]`.
   - GPUI Fast leaves this workspace: it declares `links = "gpui"`, as GPUI `main` now does, so the two cannot share one lock.
     The `gpui-fast` features stay, empty.
   - `gpui-base` asks for `ashpd 0.13` on Linux, as the GPUI fork does (upstream uses 0.14, which is zbus 6): Linux builds
     one zbus.
   - The sources follow GPUI `main`'s changes: `FontFeatures::new` with a `FontFeatureTag`, `Menu` and `MenuItem` for the
     deprecated `OwnedMenu` and `OwnedMenuItem`, no `runtime_shaders` on `gpui_platform_apple` (the Metal shaders moved to
     `gpui_renderer_metal`), `SystemNotification` with `sound: None` (a field of the GPUI fork), and `aria_position_in_set`
     taking the one-based position (GPUI converts it to AccessKit's zero-based index, #539). Some tests follow the same changes.
   - `gpui-shell` takes usvg 0.51, as GPUI `main` does.

   It disappears when the kit moves to the next GPUI release.

Patches that fix a bug or add a feature come next, each offered upstream as a pull request with its `## Public API` section and
no 1.x breaking change. Each commit message says why the change exists and where upstream it went.

## Re-syncing

`main` follows upstream. `vipera` moves on purpose: every two weeks, and earlier once two of our fixes or features have merged
upstream. The next re-sync is due 2027-01-10. Before a re-sync rewrites `vipera`, its head is tagged `vipera-YYYY-MM-DD`, so
commits that Vipera once pinned stay reachable. A re-sync rebases the patches onto a new upstream commit, drops each one that
upstream now has, and Vipera then pins the new head. When `vipera` carries nothing that upstream lacks, Vipera goes back to the
crates.io release and this branch stops.
