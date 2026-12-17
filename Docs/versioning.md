# Versioning — proposal

Status: proposal, 17 Dec 2026. Nothing here is implemented yet; the tree still versions as
described under "Today".

TETRA Voxcaster gets its own [semantic version](https://semver.org/). The version carries no
commit hash, and a station offers an update only when that version goes up. The upstream
releases this fork is built on are recorded as the *base*, next to the version, not inside it.

## Today

| Constant (`tetra-core/src/lib.rs`) | Value | Meaning |
|---|---|---|
| `BOST_VERSION` | `0.8.1` | The bost-flowstation release last merged from `upstream` (Aitorrio) |
| `UPSTREAM_VERSION` | `0.4.0` | The Cargo workspace version, which tracks FlowStation |
| `GIT_HASH` | `18d4ccf6` | The commit the binary was built from |
| `STACK_VERSION` | `v0.8.1-18d4ccf6` | What the station reports everywhere |

The fork has no number of its own, so:

- **Any push counts as an update.** The dashboard compares `GIT_HASH` with the tip of the OTA
  branch. Since `18d4ccf` a push that only touches `Docs/` or `*.md` is filtered out, but every
  other commit is still offered, finished or not.
- **The update notes never show fork changes.** The notes are the changelog sections newer than
  the station's `BOST_VERSION` and no newer than the remote one. Both are `0.8.1`, so none
  match, and the heading `## station — fork changes on top of v0.8.1` is not a version anyway.
  The check falls back to the GitHub release for tag `v0.8.1`, which holds upstream's notes,
  and failing that to raw commit titles.
- **Every upstream merge conflicts with fork work.** Upstream bumps `BOST_VERSION` and adds
  `## v0.8.x` headings at the top of `CHANGELOG.md`, the same lines the fork edits.
- **Two stations cannot be compared by version.** Every fork build says 0.8.1.
- **Tags can collide.** The fork already holds upstream's tags (`v0.8.1`, `v0.8.0`, `v0.4.0`,
  `v0.3.0`), and `release.yml` builds a release for any `v*` tag pushed here.

## Proposed

### Three numbers, each with one owner

| Constant | Example | Meaning | Changed by |
|---|---|---|---|
| `VOX_VERSION` (new) | `1.0.0` | The fork's release | The fork, in a release commit |
| `BOST_VERSION` | `0.8.1` | bost-flowstation base | Upstream; arrives with the merge |
| Workspace `version` | `0.4.0` | FlowStation base | Upstream; arrives with the merge |
| `GIT_HASH` | `18d4ccf6` | Build commit, diagnostics only | Nobody; set at build time |

`PRODUCT_VERSION` and `STACK_VERSION` both become `v{VOX_VERSION}`, with no hash. The commit
stays available as `GIT_HASH` for the System page, the startup log and a separate `commit`
field in reports, so two builds with the same version can still be told apart when debugging.

The dashboard header shows `v1.0.0`. The System page shows
`TETRA Voxcaster v1.0.0 · base bost 0.8.1 / FlowStation 0.4.0 · commit 18d4ccf6`.

Because the fork never edits `BOST_VERSION` again, upstream's bump of that line merges without
a conflict and records the new base by itself.

### Bump rules

| Bump | When |
|---|---|
| Major | The operator has to act: a config key removed or renamed without automatic migration, a change to the Brew, Fleet Control or telemetry protocol that an older server cannot handle, a new required dependency on the Pi |
| Minor | A new feature, a new config key, or an upstream merge |
| Patch | Fixes only, no new config |

An upstream merge is a minor bump even when it brings only fixes, so "which base is this on"
moves with a visible release. It is a major bump when upstream broke config or protocol.

Documentation, README and changelog edits never bump. With the version as the trigger, they
also never show as an update, without any file filter.

### How a station decides

```mermaid
flowchart TD
    A[Update check] --> B{Source branch has VOX_VERSION?}
    B -- yes --> C{Remote VOX_VERSION > local?}
    C -- yes --> U[Offer the update<br/>notes = changelog sections local < v <= remote]
    C -- no --> N[Up to date]
    B -- "no (e.g. pointed at upstream)" --> D[Today's check:<br/>tip commit vs GIT_HASH,<br/>docs-only pushes ignored]
    D --> U
    D --> N
```

The check already fetches `crates/tetra-core/src/lib.rs` from the branch tip to read
`BOST_VERSION`; it reads `VOX_VERSION` from the same file instead. A station pointed at a
source without `VOX_VERSION` (upstream itself, someone else's fork) keeps working with the
commit comparison from `18d4ccf`.

The OTA run still installs the branch tip and still skips the build when only docs changed
since the running binary.

### Branches

The version is the trigger, so a code commit on `main` without a bump reaches stations only
with the next release. Two ways to keep that honest:

- **`main` holds releases.** Work lands on `beta` (or a feature branch) and is merged into
  `main` in the release commit that bumps the version. This fits the existing OTA channels:
  stable follows `main`, beta follows `beta`.
- **The beta channel keeps the commit comparison.** Stations on beta are offered every code
  push, as today, so testers do not wait for a bump. Beta builds report
  `v1.1.0-beta` only if the beta branch already carries the next version; otherwise they show
  the last release, and the commit tells them apart.

If code does land on `main` between releases, a station that updates for another reason
(Fleet Control, the voice-codec rebuild) installs it under the old version number. The
commit in the System page is then the only difference. Installing the release tag instead of
the branch tip removes that case; see "Open questions".

### Tags

Fork releases are tagged `vox-v1.0.0`, never `v1.0.0`, so they cannot collide with upstream
tags already in the repository or with a future upstream 1.0. `release.yml` triggers on
`vox-v*` instead of `v*`, so fetching upstream tags never starts a fork release. Upstream is
best fetched with `git fetch upstream --no-tags` from now on.

The `.deb` built by `release.yml` takes the package version from Cargo (`0.4.0` today);
`cargo deb --deb-version "$VOX_VERSION"` gives it the fork version.

### Changelog

Both changelogs keep the same entries. Headings become:

```markdown
## Unreleased

- …

## v1.0.0 — Own version number

Base: bost v0.8.1 · FlowStation v0.4.0

- …
```

- `## Unreleased` collects fork changes between releases. The update check ignores it,
  since it is not a version.
- A release renames `## Unreleased` to `## vX.Y.Z — title` and adds the `Base:` line.
- An upstream merge does not keep upstream's `## v0.8.x` headings at the top. Its notes go
  into `## Unreleased` under `### From upstream bost v0.8.2`. The parser only reads `## `
  headings, so the fork's numbering stays the only one the OTA sees.
- Older `## v0.8.1`-style sections stay below as history. They sort below `1.0.0`, so a
  station on `0.8.1` updating to `1.0.0` sees exactly the `1.0.0` notes.

### Guards

- A unit test in `tetra-core` (or next to `update_check.rs`) asserts that the newest
  versioned `## v` heading of both changelogs equals `VOX_VERSION`, so a bump without notes,
  or notes without a bump, fails `cargo test`.
- `release.yml` fails when the tag is not `vox-v{VOX_VERSION}`.

## What changes in code

| Where | Change |
|---|---|
| `tetra-core/src/lib.rs` | Add `VOX_VERSION`; `PRODUCT_VERSION` and `STACK_VERSION` become `v{VOX_VERSION}`; `BOST_VERSION` is documented as the base |
| `net_dashboard/update_check.rs` | Read `VOX_VERSION` from the remote `lib.rs`; compare versions; keep the commit comparison when it is absent; accept the `vox-v` prefix in the GitHub release fallback |
| `net_dashboard/ota_remote.rs` | `latest` becomes the remote version without a commit (`v1.1.0`) |
| `net_dashboard/server.rs` | System page and `/api` status get `base` and `commit` fields; the OTA log prints the commit next to the version |
| `net_control/fleet.rs`, `commands.rs` | `version` becomes `v1.0.0`; add `commit` to `StationHello` |
| `net_telemetry/events.rs` | `build` becomes the commit; `version` and `upstream` stay |
| `net_brew/mod.rs`, `bins/bluestation-bs/src/main.rs` | User agent and startup log print the new string; no logic change |
| `cmce/subentities/sds_bs.rs` | The `info` SDS reply prints `FlowStation v{STACK_VERSION}`, which reads `FlowStation vv0.8.1-…` today; it becomes `{PRODUCT_NAME} {STACK_VERSION}` |
| `.github/workflows/release.yml` | Trigger on `vox-v*`, check the tag, pass `--deb-version` |
| `Docs/fleet-control.md` | `version` and `latest` formats, the new `commit` field |
| `CLAUDE.md`, both changelogs | New release rule and headings |

The Brew server is outside this repository. It compares the `version` in `StationHello`
before and after an update to see that the update finished, and it may display or parse the
`v0.8.1-<commit>` form. With no hash in the version, a reinstall of the same release still
counts as done; any parsing of the commit out of `version` has to move to the new `commit`
field.

## Moving over

1. Merge the code above together with the first release commit: `VOX_VERSION = "1.0.0"`, the
   current `## station — fork changes on top of v0.8.1` section renamed to
   `## v1.0.0 — …` with `Base: bost v0.8.1 · FlowStation v0.4.0`, tag `vox-v1.0.0`.
2. Stations still on `v0.8.1-<commit>` run the old check: the tip moved by code, so they are
   offered the update and install it. Their notes for this one update come from the old logic
   (upstream's `v0.8.1` release text or commit titles), not from the `1.0.0` section.
3. From then on, stations are offered an update only when `VOX_VERSION` goes up.

## Open questions

- **Starting number.** `1.0.0` is proposed: it sits above every upstream `0.x`, so the old and
  new parsers both order it correctly, and the `vox-v` tag prefix keeps it apart from a future
  upstream 1.0. On screen, upstream numbers only appear labelled as the base.
- **Install the tag, not the branch tip.** The OTA would check out `vox-v{remote version}`
  when the tag exists, so a version always means exactly one commit. This needs the check to
  find the newest tag reachable from the channel's branch (the GitHub compare API can answer
  that) and falls back to the branch tip without a tag. Worth doing once the scheme is in use.
- **Beta versions.** Whether the beta branch carries pre-release versions (`1.1.0-beta.2`)
  that its stations compare, or keeps the commit comparison proposed above. Pre-releases need
  the parser to order the part after `-`, which it ignores today.
