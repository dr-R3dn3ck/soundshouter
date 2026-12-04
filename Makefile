build:
	# build web app first
	cd soundshouter-vite-webapp && npm install && npm run build
	# build server, which embeds webapp
	cd soundshouter && cargo build --release

# run all tests locally (the API tests serve the built web app, so build it first)
test:
	cd soundshouter-vite-webapp && npm install && npm test && npm run build
	cd soundshouter && cargo test

.PHONY: build test
