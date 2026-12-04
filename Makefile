build:
	# build web app first
	cd soundshouter-vite-webapp && npm install && npm run build
	# build server, which embeds webapp
	cd soundshouter && cargo build --release

# run all tests locally (the API tests serve the built web app, so build it first)
test:
	cd soundshouter-vite-webapp && npm install && npm test && npm run build
	cd soundshouter && cargo test

# browser end-to-end tests against the real server (temp HOME, seeded test database)
# audio player plays into the ALSA null device; E2E_AUDIO=1 make e2e uses the real one
e2e:
	cd soundshouter-vite-webapp && npm install && npm run build
	cd soundshouter && cargo build
	cd soundshouter-vite-webapp && npm run e2e

.PHONY: build test e2e
