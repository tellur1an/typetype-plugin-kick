# TypeType Plugin: Kick

A [TypeType](https://github.com/TypeType-Video/TypeType) WebAssembly plugin that adds **Kick** livestreams, VODs, clips, channels, search, and trending streams.

## Capabilities

- **Trending**: Top live streams ordered by viewer count (`web.kick.com/api/v1/livestreams`) with cursor pagination.
- **Search**: Pages through four matching creators at a time. Shows channel cards with avatars, follower counts and verification alongside live streams and recent public VODs.
- **Channel**: Channel profile, active live stream (if live), public VODs and paginated popular clips (`https://kick.com/<slug>`).
- **Video**:
  - Live streams (`https://kick.com/<slug>/live` or `https://kick.com/<slug>`) via HLS
  - VODs (`https://kick.com/<slug>/videos/<uuid>`) via HLS
  - Clips (`https://kick.com/<slug>/clips/<clip_id>` or `https://kick.com/<slug>?clip=<clip_id>`) via HLS

Live search results include stream titles, viewers, start times and categories when available. Live and VOD watch pages suggest up to 12 recordings from the creator. Clip pages suggest other public clips from the same channel. Playback can proceed when optional creator metadata is unavailable.

## Build & Verify

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release --target wasm32-unknown-unknown
```

Validate and test against live Kick using `typetype-plugin` from `TypeType-Server-Go`:

```sh
WASM=target/wasm32-unknown-unknown/release/typetype_plugin_kick.wasm
./typetype-plugin validate "$WASM"
./typetype-plugin test "$WASM"
./typetype-plugin run "$WASM" trending
./typetype-plugin run "$WASM" search "xqc"
./typetype-plugin run "$WASM" channel "https://kick.com/xqc"
```
