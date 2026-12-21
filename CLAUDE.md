# TETRA Voxcaster — working notes

Rust TETRA base station for Raspberry Pi. **TETRA Voxcaster** is a fork of bost-flowstation (Aitor, EA4HBL), which is a fork of FlowStation (Razvan Zeces / YO6RZV) / tetra-bluestation (MidnightBlueLabs). The binary, systemd unit, install paths and git repo stay on the previous names. OTA also accepts `/opt/ptbs` and the slug `Aitorrio/ptbs`; the installer does not create them. Workspace:
`crates/tetra-core`, `tetra-config`, `tetra-pdus`, `tetra-saps`, `tetra-security`, `tetra-entities` (the stack,
dashboard, network entities), `bins/bluestation-bs` (the service binary). How the process is wired:
[`Docs/architecture.md`](Docs/architecture.md).

## Where work happens

- **Upstream branch is `main`.** The installer and the stable OTA channel follow `main`. Some
  changes in this tree were pulled from `beta`; say so when it matters, and do not treat `beta`
  as the upstream branch. The old `bost` branch no longer exists on the remote.
- Current release: **v0.8.1** (`BOST_VERSION` in `crates/tetra-core/src/lib.rs`, heading in
  `CHANGELOG.md`). A release bumps both; `## vX.Y.Z — title` headings.
- One changelog: `CHANGELOG.md`. The dashboard OTA reads it from GitHub for every station; keep its format. Do not add a second file for another language. When the version scheme changes, archive this file instead of keeping a language twin.
- Current map of the process: [`Docs/architecture.md`](Docs/architecture.md). Operator-facing
  status is [`CHANGELOG.md`](CHANGELOG.md) and the README.
  [`Docs/multi-cell-status.md`](Docs/multi-cell-status.md) is the snapshot from 2026-11-06
  (v0.5.6). Design and per-phase "as built" notes: [`Docs/multi-cell-plan.md`](Docs/multi-cell-plan.md).

## Build and test

```bash
cargo build --workspace
cargo test --workspace --no-fail-fast
cargo check -p bluestation-bs --features asterisk   # Asterisk code only compiles with this feature
```

- Keep builds warning-free. The v0.5.0 note of 281 `tetra-entities` library tests is historical;
  the suites have grown since (inline `#[test]` modules plus `crates/tetra-entities/tests`).
- **Do not run `cargo fmt --all`**: the repo is not rustfmt-clean and it rewrites ~45 unrelated
  files. Format only what you touch, by hand, matching the surrounding style.
- `Cargo.lock` is committed and in sync; a build should not modify it.
- New Brew extension: add it to `HANDOVER_EXTENSIONS` in `crates/tetra-entities/src/net_dashboard/roaming.rs` and give it a category in `roamRenderBrew` (`html.rs`, Infrastructure page, formerly Roaming / Cells, "Server features"), with the label in `LANGS.en` and `LANGS.es`.
- Dashboard JS lives inside `crates/tetra-entities/src/net_dashboard/html.rs` (a `r#"…"#` raw
  string — never write `"#` inside it). Syntax-check by extracting the `<script>` blocks and running
  `node --check`. UI strings go in `LANGS.en` and `LANGS.es` (other languages fall back to EN).

## Conventions

- Commit messages: imperative summary line, short body. AI attribution is allowed in docs, PR
  text and commit trailers (`Co-Authored-By`), naming the assistant. It does not replace the human
  authors in the README credits, or the package copyright (YU5XE for this fork, and Razvan Zeces / FlowStation.Dev for the upstream work).
- Commits so far used the one-off identity `ysam <ysamouhos@gmail.com>`
  (`git -c user.name=… -c user.email=… commit`) because the first workstation had no git identity.
- Prefer small, reviewed commits; ask before pushing.

## Development rules

- **No bridging separate cores to TetraPack.** Each network keeps its own Brew core, is reached
  `via` another network's brew-server, or has no core and stays local. The station delivers that
  network's registrations, group attachments, calls, voice and SDS only to its own core.
  TetraPack is one core (`core.tetrapack.online`, or a network a brew-server already reaches).
  When a brew-server links to TetraPack and bridges talkgroups there, that bridge stays on the
  server. This station does not forward a separate core's traffic into TetraPack, or TetraPack's
  traffic into another core. Full statement: [`Docs/networks.md`](Docs/networks.md).

## Multi-cell architecture in one paragraph

Each `[[cells]]` entry runs its own radio stack (PHY→CMCE) on its own SDR thread with a config from
`StackConfig::for_extra_cell` (`cell_id`, `site_linked`). A network with two or more cells is
*site-linked* when it has Brew, when LST is enabled, or when `[networks]` is set (a network with
no core is then switched inside the station). Every cell reports registrations/floors/calls/SDS
to its `TetraEntity::Brew` slot, which is `net_site::SiteSwitch` (wrapping Brew, LST, or
`LocalNetwork`) on that network's home cell and a `CellLink` on the others. The switch routes by
carrier (unique per cell), session UUID and radio location
(`SiteDirectory`), fans calls out, copies voice through per-cell playout buffers, arbitrates one
talker per group, and re-applies the Brew routing rules before the real network sees anything.
`SiteRelay` does the same for Asterisk. MLE handles announced handover (U-PREPARE / D-NEW-CELL,
forward registration, U-RESTORE) with the switch preparing the target cell.
