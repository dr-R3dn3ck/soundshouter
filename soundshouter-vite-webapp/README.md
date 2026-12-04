# soundshouter web app

Vue 3 + Vite + Tailwind. The build (`dist/`) is embedded into the server binary, so
build the web app before the server. See the README in the repository root.

```bash
npm install
npm run dev     # dev server; forwards /api to a running `soundshouter serve` on port 8000
npm test        # unit tests (vitest)
npm run build   # dist/, embedded by the server
npm run e2e     # browser tests against the real server (needs a built server, see `make e2e`)
```
