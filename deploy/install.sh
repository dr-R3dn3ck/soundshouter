#!/usr/bin/env bash
# Installs or updates soundshouter from the GitHub release binaries, as a systemd user
# service of the calling user (the one that owns the sound device). Root is only used
# (via sudo) to install missing packages, to add the user to the "audio" group and to
# enable lingering.
#
#   curl -fsSL https://raw.githubusercontent.com/dr-R3dn3ck/soundshouter/main/deploy/install.sh | bash
#   curl -fsSL .../install.sh | bash -s -- --lan --sounds ~/sounds
#
# Running it again updates the binary and restarts the service. Existing configuration
# and data are never overwritten. See --help for the options.
set -euo pipefail

# Everything is in main(), called on the last line: with `curl | bash`, bash has read the
# whole script before anything runs, so apt-get & co. cannot eat the rest of it from stdin.
main() {
REPO="dr-R3dn3ck/soundshouter"
BIN_DIR="$HOME/.local/bin"
UNIT_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user"
CONF_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/soundshouter"

version=""        # empty = latest release
lan=0
sounds=""
service=1
deps=1
uninstall=0

say()  { printf '\033[1m==>\033[0m %s\n' "$*"; }
warn() { printf '\033[33mWarnung:\033[0m %s\n' "$*" >&2; }
die()  { printf '\033[31mFehler:\033[0m %s\n' "$*" >&2; exit 1; }

usage() {
  cat <<'EOF'
soundshouter installieren oder aktualisieren (systemd-User-Dienst)

Optionen:
  --version X.Y.Z   bestimmte Version statt der neuesten
  --lan             Web-App im Netzwerk erreichbar machen ([api] address = "0.0.0.0")
  --sounds ORDNER   Sounds aus ORDNER importieren (<Kategorie>/[<Unterkategorie>/]<name>.wav)
  --no-service      keinen systemd-Dienst einrichten, nur das Binary installieren
  --no-deps         keine Pakete installieren
  --uninstall       Dienst und Binary entfernen (Konfiguration und Daten bleiben)
  -h, --help        diese Hilfe
EOF
}

while [ $# -gt 0 ]; do
  case "$1" in
    --version)    [ $# -ge 2 ] || die "--version braucht einen Wert"; version="${2#v}"; shift 2 ;;
    --lan)        lan=1; shift ;;
    --sounds)     [ $# -ge 2 ] || die "--sounds braucht einen Ordner"; sounds="$2"; shift 2 ;;
    --no-service) service=0; shift ;;
    --no-deps)    deps=0; shift ;;
    --uninstall)  uninstall=1; shift ;;
    -h|--help)    usage; exit 0 ;;
    *)            usage >&2; die "unbekannte Option: $1" ;;
  esac
done

[ "$(id -u)" -ne 0 ] || die "nicht als root starten, sondern als der Benutzer, unter dem soundshouter laufen soll (sudo wird bei Bedarf selbst aufgerufen)."
[ "$(uname -s)" = "Linux" ] || die "es gibt nur Binaries für Linux."

if [ -n "$sounds" ]; then
  [ -d "$sounds" ] || die "Sound-Ordner nicht gefunden: $sounds"
  sounds="$(cd "$sounds" && pwd)"
fi

sudo_run() {
  if command -v sudo >/dev/null; then sudo "$@"; else die "sudo fehlt, bitte als root ausführen: $*"; fi
}

have_systemd_user() {
  command -v systemctl >/dev/null && systemctl --user show-environment >/dev/null 2>&1
}

# --- uninstall -------------------------------------------------------------------------
if [ "$uninstall" -eq 1 ]; then
  if have_systemd_user && [ -f "$UNIT_DIR/soundshouter.service" ]; then
    say "Dienst stoppen und entfernen"
    systemctl --user disable --now soundshouter.service || true
    rm -f "$UNIT_DIR/soundshouter.service"
    systemctl --user daemon-reload
  fi
  rm -f "$BIN_DIR/soundshouter"
  say "soundshouter entfernt. Konfiguration ($CONF_DIR) und Daten (~/.local/share/soundshouter) sind noch da."
  exit 0
fi

# --- architecture ----------------------------------------------------------------------
case "$(uname -m)" in
  x86_64|amd64)  arch="x86_64" ;;
  aarch64|arm64) arch="aarch64" ;;
  armv6l|armv7l|armhf|arm*)
    die "32-Bit-ARM ($(uname -m)) wird nicht unterstützt, es gibt nur Binaries für x86_64 und aarch64. Auf dem Raspberry Pi (ab 3) das 64-Bit-Raspberry-Pi-OS installieren oder selbst bauen (README, \"Selbst bauen\")." ;;
  *) die "Architektur $(uname -m) wird nicht unterstützt (Binaries gibt es für x86_64 und aarch64)." ;;
esac

# A 64-bit kernel with a 32-bit userland (older Raspberry Pi OS on a Pi 4) reports
# aarch64, but cannot run the aarch64 binary.
if [ "$arch" = "aarch64" ]; then
  userland="$(getconf LONG_BIT 2>/dev/null || echo 64)"
  if command -v dpkg >/dev/null; then
    [ "$(dpkg --print-architecture)" = "arm64" ] || userland=32
  fi
  [ "$userland" = "64" ] || die "64-Bit-Kernel, aber 32-Bit-System (armhf). Das aarch64-Binary läuft nur auf einem 64-Bit-System, z. B. Raspberry Pi OS (64-bit)."
fi

# glibc 2.28 or newer (musl systems like Alpine cannot run the binary)
glibc="$(getconf GNU_LIBC_VERSION 2>/dev/null | awk '{print $2}' || true)"
[ -n "$glibc" ] || die "keine glibc gefunden (z. B. Alpine/musl). Das Binary braucht glibc ab 2.28."
if [ "$(printf '%s\n2.28\n' "$glibc" | sort -V | head -1)" != "2.28" ]; then
  die "glibc $glibc ist zu alt, das Binary braucht 2.28 oder neuer (Debian 10, Ubuntu 20.04, Raspberry Pi OS Buster oder neuer)."
fi

# --- dependencies ----------------------------------------------------------------------
have_libasound() {
  local f
  if { ldconfig -p 2>/dev/null || /sbin/ldconfig -p 2>/dev/null; } | grep -q 'libasound\.so\.2'; then
    return 0
  fi
  for f in /usr/lib/libasound.so.2 /usr/lib64/libasound.so.2 /lib/*-linux-gnu/libasound.so.2 /usr/lib/*-linux-gnu/libasound.so.2; do
    [ -e "$f" ] && return 0
  done
  return 1
}

missing_tools=()
for t in curl tar sha256sum; do command -v "$t" >/dev/null || missing_tools+=("$t"); done

if [ "$deps" -eq 1 ] && { [ ${#missing_tools[@]} -gt 0 ] || ! have_libasound; }; then
  say "fehlende Pakete installieren (sudo)"
  if command -v apt-get >/dev/null; then
    pkgs=(curl tar coreutils ca-certificates)
    # Debian 13 / Ubuntu 24.04 renamed libasound2 to libasound2t64
    if apt-cache show libasound2t64 >/dev/null 2>&1; then pkgs+=(libasound2t64); else pkgs+=(libasound2); fi
    sudo_run apt-get update -qq
    sudo_run apt-get install -y -qq "${pkgs[@]}" </dev/null
  elif command -v dnf >/dev/null; then
    sudo_run dnf install -y curl tar coreutils alsa-lib
  elif command -v pacman >/dev/null; then
    sudo_run pacman -S --needed --noconfirm curl tar coreutils alsa-lib
  elif command -v zypper >/dev/null; then
    sudo_run zypper --non-interactive install curl tar coreutils libasound2
  else
    warn "unbekannter Paketmanager: curl, tar, sha256sum und ALSA (libasound.so.2) bitte selbst installieren."
  fi
fi
for t in curl tar sha256sum; do command -v "$t" >/dev/null || die "$t fehlt."; done
have_libasound || warn "ALSA (libasound.so.2) nicht gefunden, soundshouter wird so nicht starten."

# --- download and verify ---------------------------------------------------------------
if [ -z "$version" ]; then
  # the redirect of /releases/latest names the tag; no API call, no rate limit
  latest="$(curl -fsSLI -o /dev/null -w '%{url_effective}' "https://github.com/$REPO/releases/latest")" \
    || die "neueste Version konnte nicht ermittelt werden (Netzwerk?)."
  version="${latest##*/tag/v}"
  [[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+ ]] || die "keine Release-Version gefunden ($latest)."
fi

name="soundshouter-$version-linux-$arch"
url="https://github.com/$REPO/releases/download/v$version/$name.tar.gz"

if [ -x "$BIN_DIR/soundshouter" ]; then
  current="$("$BIN_DIR/soundshouter" --version 2>/dev/null | cut -d' ' -f2 || true)"
  [ -n "$current" ] && say "installiert: $current, neu: $version"
fi

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

say "lade $name.tar.gz"
curl -fL --proto '=https' --tlsv1.2 --progress-bar -o "$tmp/$name.tar.gz" "$url" \
  || die "Download fehlgeschlagen: $url"
curl -fsSL --proto '=https' --tlsv1.2 -o "$tmp/$name.tar.gz.sha256" "$url.sha256" \
  || die "Prüfsumme konnte nicht geladen werden: $url.sha256"

say "Prüfsumme prüfen"
(cd "$tmp" && sha256sum --quiet -c "$name.tar.gz.sha256") \
  || die "SHA-256-Prüfsumme stimmt nicht, Download verworfen."

tar -xzf "$tmp/$name.tar.gz" -C "$tmp"
[ -f "$tmp/$name/soundshouter" ] || die "Archiv enthält kein soundshouter-Binary."
"$tmp/$name/soundshouter" --version >/dev/null 2>&1 \
  || die "das Binary startet auf diesem System nicht (fehlt ALSA?): $("$tmp/$name/soundshouter" --version 2>&1 | head -3)"

# --- install ---------------------------------------------------------------------------
say "installiere nach $BIN_DIR/soundshouter"
mkdir -p "$BIN_DIR"
# replace via rename, so a running server keeps its (old) file until the restart
install -m 755 "$tmp/$name/soundshouter" "$BIN_DIR/.soundshouter.new"
mv -f "$BIN_DIR/.soundshouter.new" "$BIN_DIR/soundshouter"
bin="$BIN_DIR/soundshouter"

case ":$PATH:" in
  *":$BIN_DIR:"*) ;;
  *) warn "$BIN_DIR ist (noch) nicht im PATH. Viele Distributionen nehmen es nach dem nächsten Anmelden auf, sonst in ~/.profile ergänzen." ;;
esac

# --- configuration ---------------------------------------------------------------------
# Any command creates the default files in ~/.config/soundshouter on first use.
first_install=0
[ -f "$CONF_DIR/config.toml" ] || first_install=1
"$bin" config --data-dir >/dev/null
conf="$CONF_DIR/config.toml"
[ -f "$conf" ] || die "$conf wurde nicht angelegt."

admin_secret=""
if grep -qx 'secret = ""' "$conf"; then
  if command -v openssl >/dev/null; then
    admin_secret="$(openssl rand -hex 24)"
  else
    admin_secret="$(head -c 24 /dev/urandom | od -An -tx1 | tr -d ' \n')"
  fi
  sed -i "s/^secret = \"\"\$/secret = \"$admin_secret\"/" "$conf"
  chmod 600 "$conf"
  say "Admin-Secret erzeugt (steht in $conf)"
fi

if [ "$lan" -eq 1 ]; then
  if grep -q '^\[api\]' "$conf"; then
    grep -q '^address *= *"0\.0\.0\.0"' "$conf" \
      || warn "[api] steht schon in $conf, address dort bitte selbst auf \"0.0.0.0\" setzen."
  else
    printf '\n[api]\naddress = "0.0.0.0"\nport = 8000\n' >> "$conf"
    say "Web-App im Netzwerk erreichbar ([api] address = \"0.0.0.0\")"
  fi
fi

if [ -n "$sounds" ]; then
  say "Sounds importieren aus $sounds"
  "$bin" import "$sounds"
fi

# --- audio access ----------------------------------------------------------------------
# A user service that runs without a login session (lingering, e.g. a headless Pi) gets
# no device ACLs from logind, so it needs the "audio" group to open /dev/snd directly.
# With PipeWire or PulseAudio the sound server handles access; adding the group there
# can lock other programs out of the device, so leave it alone.
regroup=0
sound_server=0
if have_systemd_user; then
  for s in pipewire.service pipewire.socket pulseaudio.service pulseaudio.socket; do
    if systemctl --user is-active --quiet "$s"; then sound_server=1; fi
  done
fi
if [ "$sound_server" -eq 0 ] && getent group audio >/dev/null && ! id -nG | tr ' ' '\n' | grep -qx audio; then
  say "Benutzer $USER zur Gruppe audio hinzufügen (sudo)"
  sudo_run usermod -aG audio "$USER" && regroup=1
fi

# --- systemd user service --------------------------------------------------------------
started=0
if [ "$service" -eq 1 ]; then
  if ! have_systemd_user; then
    warn "kein systemd-User-Manager erreichbar (per SSH als dieser Benutzer anmelden, nicht per su/sudo -u). Dienst nicht eingerichtet; Start von Hand: $bin serve"
  else
    say "systemd-User-Dienst einrichten"
    mkdir -p "$UNIT_DIR"
    install -m 644 "$tmp/$name/soundshouter.service" "$UNIT_DIR/soundshouter.service"
    systemctl --user daemon-reload
    systemctl --user enable soundshouter.service >/dev/null
    if [ "$regroup" -eq 1 ]; then
      warn "die neue Gruppe audio gilt erst nach einem Neustart (sudo reboot); danach startet der Dienst von selbst."
    else
      systemctl --user restart soundshouter.service
      started=1
    fi

    # start at boot without logging in
    if [ "$(loginctl show-user "$USER" -p Linger --value 2>/dev/null)" != "yes" ]; then
      loginctl enable-linger "$USER" 2>/dev/null || sudo_run loginctl enable-linger "$USER" \
        || warn "Lingering nicht aktiviert: der Dienst startet erst, wenn $USER angemeldet ist."
    fi
  fi
fi

# --- summary ---------------------------------------------------------------------------
port=8000
host=127.0.0.1
if grep -q '^address *= *"0\.0\.0\.0"' "$conf"; then
  # first non-loopback IPv4 address (hostname -I is missing on some distributions)
  host="$(ip -4 -o addr show scope global 2>/dev/null | awk '{split($4, a, "/"); print a[1]; exit}' || true)"
  host="${host:-$(hostname)}"
fi
p="$(sed -n '/^\[api\]/,/^\[/{s/^port *= *\([0-9]*\).*/\1/p}' "$conf" | head -1)"
[ -n "$p" ] && port="$p"

if [ "$started" -eq 1 ]; then
  sleep 2
  systemctl --user is-active --quiet soundshouter.service \
    || warn "der Dienst läuft nicht. Logs: journalctl --user -u soundshouter -e"
fi

echo
say "soundshouter $version ist installiert."
echo "    Web-App:      http://$host:$port"
[ -n "$admin_secret" ] && echo "    Admin-Secret: $admin_secret   (in der Web-App unter Admin eingeben)"
echo "    Konfiguration: $conf"
[ "$service" -eq 1 ] && echo "    Logs:         journalctl --user -u soundshouter -f"
if [ -z "$sounds" ] && [ "$first_install" -eq 1 ]; then
  echo "    Sounds:       soundshouter import <ordner>   (oder über die Web-App hochladen)"
fi
if [ "$lan" -eq 0 ] && [ "$host" = "127.0.0.1" ]; then
  echo "    Nur lokal erreichbar. Fürs Netzwerk: erneut mit --lan aufrufen."
fi
[ "$started" -eq 1 ] && [ "$first_install" -eq 0 ] && echo "    Nach Änderungen an der Konfiguration: systemctl --user restart soundshouter"
exit 0
}

main "$@"
