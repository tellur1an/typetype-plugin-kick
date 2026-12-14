# TypeType Plugin: Kick

A [TypeType](https://github.com/TypeType-Video/TypeType) WebAssembly plugin that adds **Kick** livestreams, VODs, clips, channels, search, and trending streams.

## Capabilities

- **Trending**: Top live streams ordered by viewer count (`web.kick.com/api/v1/livestreams`) with cursor pagination.
- **Search**: Shows channel cards with avatars, follower counts and verification alongside live streams and recent public VODs.
- **Channel**: Channel profile, active live stream (if live), and public VODs (`https://kick.com/<slug>`).
- **Video**:
  - Live streams (`https://kick.com/<slug>/live` or `https://kick.com/<slug>`) via HLS
  - VODs (`https://kick.com/<slug>/videos/<uuid>`) via HLS
  - Clips (`https://kick.com/<slug>/clips/<clip_id>` or `https://kick.com/<slug>?clip=<clip_id>`) via HLS

TypeType 1.23 can show channel cards in search and up to 12 other recordings from the same creator on the watch page. Playback can proceed when optional creator metadata is unavailable.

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
