# Customization acceptance

## Online subtitles implementation checkpoint

The draft desktop workflow uses the official [OpenSubtitles REST API](https://opensubtitles.stoplight.io/docs/opensubtitles-api) with a per-session application key. The service validates query/language/key input, caps results and response sizes, maps authentication and rate-limit errors, downloads only HTTPS links, accepts only SRT/ASS/SSA/WebVTT, rejects malformed or non-UTF-8 content, prevents overwrite, and forwards the saved subtitle to the playback engine. The desktop integration test exercises the visible result list, download, saved VTT file and add-to-playback callback through a fake provider. Service tests cover key and origin validation, cancellation, metadata filtering, safe filenames, supported formats, malformed downloads and actionable HTTP failures. The new subtitle module has 96.54% line coverage in local `cargo llvm-cov` output. This is implementation evidence only: live provider credentials, account limits and visual playback on real media remain pending, so the gap stays in progress and no medal is claimed.

Implementation source: f957f4da08af3a4a1171f3ac5f5475068ba6d887.

Implementation source: f957f4da08af3a4a1171f3ac5f5475068ba6d887.

[Three-platform desktop acceptance](https://github.com/marksmayo/foxide/actions/runs/43972156451), [platform checks and coverage gates](https://github.com/marksmayo/foxide/actions/runs/43972156649), [native playback controls](https://github.com/marksmayo/foxide/actions/runs/43972156518), [compositor regression](https://github.com/marksmayo/foxide/actions/runs/43972156442), Windows packaging and [CodSpeed](https://github.com/marksmayo/foxide/actions/runs/43972156363) pass for the implementation source.

| Coverage scope | Measured line coverage |
|---|---:|
| Default Rust workspace | 95.44% |
| New settings module | 94.19% |
| Full feature-gated desktop/GPU Rust | 82.83% |

The default and new-module scopes exceed 90%. Full desktop/GPU coverage remains below the 90% target; no badge or claim treats default coverage as full application coverage. All 111 Python tests pass after refreshing the three feature claims.

CodSpeed reports 263 existing cases unchanged and 16 new cases, with no regressions. Five existing optimized-out cases and three syscall-dominated cases retain measurement warnings. The 279 cases run across six targets. This is CPU policy/settings evidence, not a displayed-frame, startup, GPU-power or battery measurement.

Intermediate combined-crate builds regressed existing tiny state benchmarks despite unchanged policy source. Explicit inlining and duration rewrites did not fully solve that; those experimental policy edits were reverted. Settings parsing/storage and its 16 benchmarks now live in the separate player-settings crate/target. The original playback-policy library and existing action benchmark source are byte-for-byte unchanged from main; the full hosted comparison is green with every existing case retained and thresholds unchanged. This result is consistent with code-generation coupling, rather than evidence of a player-wide speed gain.

Three feature events are accepted: editable keys, customizable light/dark skins with an editable accent, and compact music layout. Counts after scoring are 34 Windows / 33 macOS / 32 Linux feature golds. The different totals reflect platform eligibility and omitted universal events; do not add them across platforms. All 46 other baseline feature gaps remain queued in remaining.json.

The README retains previously collected playback measurements and their original source/run identities. This feature-score refresh does not represent a new full playback benchmark run. The raw measurement bundles remain byte-for-byte unchanged. Medal tables and feature matrices remain above all charts, and universal gold events remain excluded.

## Audit checkpoint a31fb55

[Hosted desktop/GPU coverage](https://github.com/marksmayo/foxide/actions/runs/44007076549) measured **90.605%** (3,115/3,438 lines), including real desktop startup/shutdown, normal/compact previews and compositor tests. The 90% aggregate gate passed without source exclusions. CodSpeed passed at this checkpoint after the single-pass statistics change. The later video-site implementation requires its own new verification; these numbers are not a claim for later commits. The Windows loopback HTTP fixture subsequently received an explicit blocking-mode/partial-read correction.

## Video-site protocol checkpoint 4c3dd798

[Native helper acceptance](https://github.com/marksmayo/foxide/actions/runs/44011195496) passed on Windows, macOS and Linux: an explicitly selected helper with spaces/commas in its filename returned separate video/audio streams; mpv forwarded the HTTP headers and initialized both decoders through an internal restart. This is deterministic protocol acceptance, not a claim of live-site availability. The compositor job hit an upstream FFmpeg-header incompatibility after ubuntu-latest advanced; the pinned mpv regression build now uses ubuntu-24.04, matching the independent control job.

## Artwork compositor checkpoint 5b9f90a

The [hosted compositor run](https://github.com/marksmayo/foxide/actions/runs/44017373925) passed all twelve uninstrumented trials and the instrumented artwork/motion compositor checks. The actual decoded cover appears upright after Slint composition:

![Actual hosted shared-texture artwork output](images/artwork-native.png)

The later null-output metadata coverage pass exposed an unsupported new V_FFV1 tag in its fixture on the older distribution engine. The fixture now uses lossless H.264; this checkpoint is not a claim that the aggregate coverage job passed. Shader inversion also produced the expected cyan/yellow output before the deliberate compile-error test exposed a missing render-API warning prefix, corrected in 0d936a03. Both features remain unawarded until their current acceptance is green.

## Accepted native/services checkpoint 8e1abde

[All-platform live provider acceptance](https://github.com/marksmayo/foxide/actions/runs/44062762763), public desktop callbacks, native metadata/protocol tests, packaging, CodSpeed and the [actual compositor/coverage run](https://github.com/marksmayo/foxide/actions/runs/44062770533) pass. The latter measured **90.85%** (3,872/4,262 lines). Real music audio advances its clock, selected decoder properties identify actual decoders, and page identity survives extraction. Twelve trials verify shared-texture artwork, shader inversion, compile-error reporting and restored pixels.

Internet-radio directory, video-site URL playback with an explicit helper, embedded artwork and user GPU shaders are now accepted: **7 of 49 original gaps closed; 42 remain**. Exact per-platform evidence is in acceptance.json. Null-output live checks and software-GL compositor proofs do not certify native GPU power, physical audio routes or displayed TTFF. Existing competitive performance measurements were preserved byte-for-byte during the feature-score refresh.

## Manual ICC checkpoint c824368

All checks passed, including CodSpeed, three-platform UI/native profile application/reset, twelve compositor trials and the 90% aggregate gate. Actual pixels changed RGB **128 → 55 → 128**, matching the independent Little CMS fixture. Full desktop/GPU line coverage: **90.59%**, 4,024/4,442 lines. This accepts manual RGB display-profile selection for the session; automatic per-monitor profile discovery/switching and physical calibration remain outside the claim. **8 original gaps accepted; 41 remain.** Exact immutable jobs are recorded in acceptance.json.

## Chromecast physical acceptance checklist

The desktop Cast panel, bounded discovery, explicit certificate review, remembered receiver settings and playback worker have deterministic UI/service coverage. Physical receiver confirmation currently covers silent H.264 video and pause/seek/resume/stop for a 30-second window on two receivers. It does not yet establish physical desktop-panel acceptance, audible audio, or codecs beyond H.264. No Chromecast feature medal is claimed.

For the remaining owner-device check, use a local test file and report each item as pass, fail or blocked:

| Check | Result |
|---|---|
| Discover a local receiver in the Cast panel | Pending |
| Review its certificate pin and explicitly remember it | Pending |
| Close and reopen the panel; confirm the remembered receiver appears | Pending |
| Forget the receiver and confirm it is removed | Pending |
| Start local video and verify moving playback; pause, seek, resume and stop | Pending |
| Start local audio and verify it is audible; then stop it | Pending |

Report behavior only. Do not include receiver names, addresses, certificate fingerprints, or private media paths in the PR or repository. Update this checklist and `remaining.json` only after the results are reported; a failure should be recorded as a concrete follow-up rather than treated as acceptance.

## System media controls implementation checkpoint

The desktop adapter connects playwire to the existing player action/state path for Windows SMTC, macOS Now Playing, and Linux MPRIS. It attaches once the desktop engine is ready, including before a track loads, and rate-limits retries while the native window handle is not ready. It publishes title, artist, album, playback state, seek position and supported transport capabilities; OS callbacks are queued back to the Slint event loop. Local file paths and artwork URLs are withheld from system metadata. Unit tests cover idle attachment retry policy, command routing, idempotent play/pause state, metadata, stop clearing, seek limits and per-track identity. A native libmpv acceptance test and tagged fixture are wired into the Linux native-controls workflow. Local Windows desktop/UI tests and strict UI clippy pass; hosted all-platform session and coverage evidence is pending. This remains in progress until hosted OS checks and user-facing interaction are verified.

## Touch and trackpad gesture implementation checkpoint

The desktop video surface maps horizontal trackpad scroll and horizontal pointer/touch drags to relative seeking, and vertical scroll/drags to volume. The software-window UI test checks the 31px/32px gesture threshold, seek direction and ±15-second clamps, volume limits, scroll behavior, and disabled playback state. This remains in progress until physical trackpad and touchscreen behavior is verified; no feature medal is claimed.

## Game controller navigation implementation checkpoint

The desktop now polls standardized gamepad events and routes D-pad focus traversal, confirm/back, playback toggle and previous/next through Slint or the shared playback action path. It surfaces controller connection and disconnection events without publishing device names. Mapping tests cover supported and ignored controls. Linux CI explicitly installs libudev development headers for the gilrs backend. This remains in progress until physical hot-plug and focus-order behavior is verified on supported desktop platforms.


## WebDAV browser implementation checkpoint

The desktop Media menu opens an asynchronous WebDAV browser with direct-child listings and existing playback integration. Depth-one PROPFIND replies are bounded to 2 MiB, parsed with namespace-aware XML, and filtered to same-origin children of the active collection. Parent, nested, cross-origin, query-bearing, credential-bearing, and encoded-separator links are ignored. Optional Basic credentials are not saved, are zeroized when the request ends, enter curl over bounded stdin rather than its arguments or a temporary file, and are refused over remote plain HTTP. The password field is masked and cleared when the panel closes. Tests cover an authenticated local server, request depth/body, size and cancellation limits, hostile hrefs, and a software-rendered desktop flow that loads rows and refuses an out-of-collection media URL. Hosted platform checks and interaction with a real WebDAV server remain pending; this feature stays in progress without a medal.

## Windows physical interface acceptance checklist

Use a local media file with visible video and, for system-media checks, title and artist metadata. Record each result as pass, fail, or blocked. Remove private file paths from any log excerpt.

| Feature | Check | Result |
|---|---|---|
| Seek thumbnails | Hover at multiple timeline positions; preview frames update while playback stays put. Click to seek. | Pass — Windows desktop smoke on generated H.264: distinct 00:01/00:02 previews while paused at 00:03; click sought to 00:02.13 |
| Picture in picture | Enter during playback; confirm separate always-on-top window, playback continuity, return and close behavior, focus and display movement. | Pending physical focus/multi-display acceptance |
| System media controls | Verify title/artist, play/pause, previous/next, seek, state changes and stop in OS session. | Hosted Windows SMTC session passed; manual user-visible checks on Windows, macOS and Linux pending |
| Trackpad/touch gestures | Check short drag threshold, horizontal seek, vertical volume, clamps and control isolation on physical hardware. | Pending physical device checks |
| Controller navigation | Check hot-plug, focus order, confirm/back, playback controls and unsupported buttons. | Pending physical device checks |

The Windows gesture smoke used a generated H.264 fixture: a 40 px horizontal drag moved playback from 0 to 2 seconds; a 40 px downward drag changed volume from 100 to 95. Injected horizontal scroll moved playback from about 2.97 to 1.97 seconds, and vertical scroll changed volume from 95 to 97.5. These results cover software event dispatch, not physical trackpad/touchscreen behavior.

## Subtitle acceptance refresh on 2026-12-02

PR #41 is merged with all seven hosted workflows passing on its exact head `7aae91c`. On that Windows source snapshot, 22 `player-services` tests and 33 desktop UI tests passed; one Windows user-session-only system-media test was ignored. The full default-feature workspace coverage gate passed at **92.28% lines**. Live OpenSubtitles account/provider behavior and visible playback of a downloaded subtitle against real media remain unverified, so the gap stays in progress and receives no medal.

## Exact-main Windows native playback evidence (`b98b8a8`, 2026-12-03)

On a clean worktree whose Git tree matches `origin/main` at `b98b8a89064b09e596fc638795c2c91a8e2ece32`, generated local fixtures and the repository's libmpv runtime passed five ignored native acceptance tests:

- Embedded title/artist/album metadata reached the player snapshot.
- Intro chapter markers reached the player snapshot.
- The production audio-visualization filter processed a generated frequency-sweep WAV while playback advanced.
- Next and Previous selected the expected audio queue items.
- Mixed 44.1 kHz and 48 kHz tones produced a 4,000 ms decoded PCM capture with the expected 440 Hz and 880 Hz tracks and **0 ms longest internal silence** at the automatic transition.

These checks establish native decoded playback, snapshot, and compositor-pipeline behavior. PCM capture is not listening through a physical output device; physical multi-track listening and receiver-confirmed HD passthrough remain pending. The generated fixtures were temporary, ignored local files.

The exact-main desktop suite passed: player-ui library 35/35, desktop binary 53 passed and one Windows-session test ignored, shortcuts 1/1, and state integration 15/15. Workspace coverage passed the 90% line gate at **92.03%** (6,733/7,316 lines) and **91.03%** regions (10,766/11,827).

The ignored Windows SMTC session test was also run locally. Windows accepted session setup and state publication, but its session manager exposed zero sessions, so the test skipped metadata readback and transport assertions. This result does not verify local Windows SMTC behavior; the PR #56 hosted session evidence remains the available successful Windows integration check. No new feature medal is claimed.

The exact-main Windows audio-export checks also passed on `b98b8a8`: 12 WAV/FLAC path and container-trimming unit tests passed, and three native export guards passed, including refusing to overwrite an existing destination without changing its contents. With the repository's ignored local libmpv runtime selected explicitly, the native export integration test created WAV and FLAC files from a generated one-second, 44.1 kHz tone; the files had valid RIFF/WAVE and FLAC signatures, and both reported exactly 44,100 samples. This verifies local native encoding and output structure, not packaged-release export, physical listening, or the remaining user-session cancellation/overwrite check. No medal is claimed.
