#!/usr/bin/env bash
# Builds the release binary inside a manylinux_2_28 container (AlmaLinux 8, glibc 2.28),
# so it runs on every common Linux distribution from about 2019 on: Debian 10+,
# Ubuntu 20.04+, Raspberry Pi OS (64 bit) Buster+, Fedora, Arch, ...
#
# Called by .github/workflows/ci.yml; to try it locally (after `npm run build` in
# soundshouter-vite-webapp):
#   docker run --rm -v "$PWD":/work -w /work quay.io/pypa/manylinux_2_28_$(uname -m) bash ci/build-release.sh
#
# SQLite is compiled in (feature bundled-sqlite). The only libraries the binary needs
# from the system are glibc and ALSA (libasound.so.2), which every Linux with sound has.
set -euo pipefail

arch="$(uname -m)"
test -f soundshouter-vite-webapp/dist/index.html || { echo "build the web app first (npm run build)"; exit 1; }

dnf install -y -q alsa-lib-devel pkgconf-pkg-config
if ! command -v cargo >/dev/null; then
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable
  . "$HOME/.cargo/env"
fi

cd soundshouter
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-target/release-$arch}"
# profile "dist" (Cargo.toml): thin LTO, optimized for size, debug info stripped
cargo build --profile dist --locked --features bundled-sqlite
bin="$CARGO_TARGET_DIR/dist/soundshouter"

echo "--- shared libraries"
ldd "$bin"
needed="$(objdump -T "$bin" | grep -o 'GLIBC_[0-9.]*' | sort -uV | tail -1)"
echo "--- newest glibc symbol version: $needed"
case "$needed" in
  GLIBC_2.[0-9]|GLIBC_2.1[0-9]|GLIBC_2.2[0-8]) ;;
  *) echo "binary needs $needed, newer than glibc 2.28"; exit 1 ;;
esac
"$bin" --version

version="$("$bin" --version | cut -d' ' -f2)"
name="soundshouter-$version-linux-$arch"
out="../dist/$name"
rm -rf "$out"
mkdir -p "$out"
cp "$bin" "$out/"
cp ../README.md ../deploy/soundshouter.service "$out/"
tar -C ../dist -czf "../dist/$name.tar.gz" "$name"
rm -rf "$out"
(cd ../dist && sha256sum "$name.tar.gz" > "$name.tar.gz.sha256")
# the container runs as root: hand the results back to the owner of the checkout
chown -R "$(stat -c '%u:%g' ..)" ../dist "$CARGO_TARGET_DIR"
ls -l ../dist
