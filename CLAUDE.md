# soundshouter

Rust server (`soundshouter/`: Rocket, Diesel/SQLite, rumqttd, rodio) that embeds the
Vue/Vite web app (`soundshouter-vite-webapp/`). User-facing texts are German, code and
comments English.

- `make test`: web app tests (vitest), web app build, server tests (cargo test)
- `make e2e`: Playwright against the real server (temp HOME, ALSA null device)
- `make build`: release build. The web app must be built before the server
  (rust-embed reads `soundshouter-vite-webapp/dist` at compile time).
- Server tests use `test_util::test_config`, which switches the per-client rate limits
  off; tests of the limits set `conf.limits` themselves. The e2e server does the same
  in `e2e/global-setup.js`.
- New API routes go into `build_rocket_with` and `ApiDoc` in `src/api.rs`, and into the
  path list of the test `openapi_document_lists_all_endpoints`.
- Admin routes take the `Admin` guard (`src/uploads.rs`), header `X-Admin-Secret`.
- The MQTT broker stays reachable from the network on purpose (hardware buttons).
- CI: `.github/workflows/ci.yml`, release binaries via `ci/build-release.sh`.
