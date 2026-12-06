# soundshouter – play sounds whenever needed

Wer kennt das nicht: Du sitzt mit deinen Dudes bei einer gepflegten Partie Mensch-ärgere-dich-nicht, rasierst gerade zwei gegnerische Spielfiguren übern Rasen und denkst dir „ULTRAKILL“. Wenn jetzt der passende Sound in klassischer Quake-3-Manier aus den Lautsprechern käme, um deinen Sieg zu zementieren – ein Traum würde in Erfüllung gehen. Genau dafür gibt es den soundshouter.

Der soundshouter ist ein Soundboard für die LAN: Ein kleiner Server (gern ein Raspberry Pi) hängt an den Lautsprechern, alle Gäste drücken im Browser auf SHOUT. Dazu kommen eine gemeinsame Musik-Warteschlange mit Spotify, eine Bestenliste und ein Spiel für zwischendurch.

![Shouter: alle Sounds, Kategorien und unten links der laufende Song](docs/screenshots/shouter.png)

## Inhalt

- [Features](#features)
- [Schnellstart](#schnellstart)
- [Installation](#installation)
- [Benutzung](#benutzung)
- [Admin](#admin)
- [Party-Modus](#party-modus)
- [Konfiguration](#konfiguration)
- [Netzwerk und Sicherheit](#netzwerk-und-sicherheit)
- [MQTT und Hardware-Buttons](#mqtt-und-hardware-buttons)
- [Sichern und Aktualisieren](#sichern-und-aktualisieren)
- [Fehlersuche](#fehlersuche)
- [Entwicklung](#entwicklung)

## Features

**Sounds**
- Spielt lokale Sounddateien (mp3, ogg, wav, flac) über die Lautsprecher am Server ab, mehrere dürfen sich überlagern.
- Ein Ordner mit Audiodateien wird eingelesen, aus den Unterordnern werden Kategorien und Unterkategorien.
- Jeder kann Sounds hochladen und im Browser zuschneiden, ein Admin gibt sie frei.

**Web-App** (im Server eingebettet, läuft auf Handy und Desktop)
- Suche oben rechts: Sounds und Musik in einem Ergebnisfenster, in jeder Ansicht.
- Kategorien, Favoriten, Live-Laufschrift mit allen Shouts, Nicknames, Bestenliste.

![Suche oben rechts: Sounds und Musik in einem Fenster](docs/screenshots/suche.png)
- „Kellerkind“, ein Spiel für zwischendurch.

**Party-Modus**

<p>
  <img src="docs/screenshots/party.png" alt="Party: läuft gerade, Suche und Warteschlange mit Stimmen" width="68%">
  <img src="docs/screenshots/handy-party.png" alt="Party auf dem Handy" width="27%">
</p>

- Gäste suchen Songs, Künstler und Alben, wünschen sich Songs unter ihrem Nickname und stimmen dafür (▲) oder dagegen (▼).
- Der soundshouter spielt die Warteschlange über Spotify ab (meiste Stimmen zuerst) und senkt die Musik, wenn ein Sound kommt.
- Füllmusik aus gemerkten Playlists, Export der Party als Spotify-Playlist, Apple Music experimentell.

**Für Admins**
- Steuerung in jeder Ansicht: alles pausieren, Musik starten, stoppen (mit Ausblenden) und überspringen.
- Mischpult für Haupt-, Sound- und Musiklautstärke.
- Uploads freigeben, Sounds und Kategorien verwalten, Laufschrift-Texte ändern, Bestenliste bereinigen.
- Hinweis bei neuen Uploads, auch als Systembenachrichtigung.

**Hardware**
- Eingebauter MQTT-Broker: Buttons (ESP32 und Ähnliches) spielen Sounds, indem sie eine Sound-ID senden.

## Schnellstart

Als Dienst mit einem Befehl, siehe [Installationsskript](#installationsskript-debian-raspberry-pi-os-ubuntu-). Oder zum Ausprobieren von Hand:

```bash
# Binary für deinen Rechner von den Releases holen (x86_64 oder aarch64)
tar xzf soundshouter-2.0.0-linux-x86_64.tar.gz
cd soundshouter-2.0.0-linux-x86_64/
./soundshouter import ~/meine-sounds   # Ordner: <Kategorie>/[<Unterkategorie>/]<name>.mp3
./soundshouter serve
```

Dann <http://127.0.0.1:8000> öffnen. Damit andere Rechner im LAN mitmachen können, siehe [Im Netzwerk erreichbar machen](#im-netzwerk-erreichbar-machen). Für Admin-Funktionen ein [Secret setzen](#admin).

## Installation

### Installationsskript (Debian, Raspberry Pi OS, Ubuntu, …)

```bash
curl -fsSL https://raw.githubusercontent.com/dr-R3dn3ck/soundshouter/main/deploy/install.sh | bash
# mit Optionen, z. B. im LAN erreichbar und gleich Sounds importieren:
curl -fsSL https://raw.githubusercontent.com/dr-R3dn3ck/soundshouter/main/deploy/install.sh | bash -s -- --lan --sounds ~/meine-sounds
```

Als der Benutzer ausführen, unter dem soundshouter laufen soll (nicht als root, `sudo` fragt es bei Bedarf selbst). Das Skript holt das passende Release-Binary (`x86_64` oder `aarch64`), prüft die SHA-256-Prüfsumme, installiert ALSA falls nötig (apt, dnf, pacman, zypper), legt die Konfiguration mit einem zufälligen Admin-Secret an und richtet den [systemd-Dienst](#als-dienst-systemd) samt Start beim Booten ein. Am Ende zeigt es Adresse und Admin-Secret. Auf einem Raspberry Pi ohne PipeWire kommt der Benutzer in die Gruppe `audio`.

Weitere Optionen: `--version X.Y.Z`, `--no-service` (nur das Binary), `--no-deps`, `--uninstall` (Konfiguration und Daten bleiben). Erneut ausführen aktualisiert auf die neueste Version; Konfiguration und Daten bleiben unverändert. 32-Bit-Systeme (Raspberry Pi OS 32-bit/armhf) werden nicht unterstützt, dort bricht das Skript mit einem Hinweis ab.

### Fertiges Binary

Unter [Releases](https://github.com/dr-R3dn3ck/soundshouter/releases) liegen Binaries für Intel/AMD (`x86_64`) und ARM (`aarch64`, Raspberry Pi 3/4/5 mit 64-Bit-System), jeweils mit SHA-256-Prüfsumme. Zwischenstände baut die CI bei jedem Lauf unter *Actions*.

Die Binaries brauchen nur glibc ab 2.28 und ALSA (`libasound.so.2`). Das haben Debian ab 10, Ubuntu ab 20.04, Raspberry Pi OS ab Buster, Fedora, Arch und alle anderen gängigen Distributionen mit Sound. SQLite ist einkompiliert.

### Als Dienst (systemd)

`deploy/soundshouter.service` ist eine User-Unit, die Schritte stehen in der Datei. Kurz:

```bash
cp soundshouter ~/.local/bin/
cp deploy/soundshouter.service ~/.config/systemd/user/
systemctl --user enable --now soundshouter
loginctl enable-linger "$USER"     # startet auch ohne Anmeldung beim Booten
```

Logs: `journalctl --user -u soundshouter -f`

### Selbst bauen

Benötigt werden [Rust](https://rustup.rs/), [Node.js mit npm](https://nodejs.org/) und die Entwicklerpakete für ALSA und SQLite 3:

| System | Pakete |
| --- | --- |
| Debian, Ubuntu, Raspberry Pi OS | `libasound2-dev libsqlite3-dev pkg-config` |
| Fedora | `alsa-lib-devel sqlite-devel` |
| Arch | `alsa-lib sqlite` |

```bash
make build    # baut erst die Web-App, dann den Server, der sie einbettet
soundshouter/target/release/soundshouter serve
```

Die Reihenfolge ist wichtig: Der Server bettet `soundshouter-vite-webapp/dist` beim Kompilieren ein.

## Benutzung

```bash
soundshouter import <ordner>   # Sounds einlesen: <Kategorie>/[<Unterkategorie>/]<name>.wav
soundshouter serve             # Web-App, API, MQTT-Broker und Audio-Player starten
soundshouter list paths        # alle Sounds auflisten (oder: list jsonl, mit IDs)
soundshouter backup <ordner>   # Datenbank und Sounddateien sichern, auch im laufenden Betrieb
soundshouter config --data-dir # Datenordner anzeigen
soundshouter reset             # Datenbank und Sounds löschen (--include-config: auch die Konfiguration)
soundshouter --version
```

Nach `serve` läuft die Web-App auf <http://127.0.0.1:8000>, die API-Dokumentation auf `/swagger-ui/`.

Die Ansichten der Web-App, in der Reihenfolge des Menüs:

| | Ansicht | Wofür |
| --- | --- | --- |
| 01 | Kategorien | Seitenleiste; darunter „Läuft gerade“ und für Admins die Steuerung |
| 02 | Shouter | alle Sounds, Favoriten, SHOUT |
| 03 | Party | Musik wünschen und abstimmen (nur mit Party-Modus) |
| 04 | Hochladen | eigene Sounds hochladen und zuschneiden, „Meine Uploads“ |
| 05 | Leaderboard | Bestenliste aus Shouts und Spielpunkten |
| 06 | Kellerkind | Spiel |
| 07 | Admin | Anmeldung mit dem Secret, Verwaltung |

Es gibt keine Konten. Jeder Browser bekommt einen Nickname (z. B. „Gast-123“), den man oben rechts ändern kann. Er erscheint in der Laufschrift, in der Bestenliste und bei Musikwünschen.

## Admin

Admins weisen sich in der Web-App unter **Admin** mit einem Secret aus der `config.toml` aus:

```toml
[admin]
secret = "..."   # lang und zufällig, z. B. aus: openssl rand -hex 24
```

Ohne Secret sind alle Admin-Funktionen aus. Nach fünf falschen Versuchen ist die Adresse eine Minute gesperrt.

Angemeldet hat ein Admin:

![Admin-Steuerung mit Mischpult, in jeder Ansicht über den Button unten in der Seitenleiste](docs/screenshots/admin-steuerung.png)

- **Steuerung** (Button unten in der Seitenleiste, auf dem Handy in der unteren Leiste), in jeder Ansicht: alles pausieren und fortsetzen, Musik starten, stoppen (blendet über 5 Sekunden aus) und überspringen, dazu das Mischpult.
- **Pause**: Während der Pause wird nichts abgespielt, auch nicht über MQTT; laufende Sounds brechen sofort ab, die Musik pausiert mit.
- **Mischpult**: Hauptlautstärke, Sounds, Musik und wie stark die Musik bei einem Sound leiser wird. Die Werte bleiben über Neustarts erhalten.
- **Uploads** freigeben (mit Korrektur von Name und Kategorie) oder ablehnen. Neue Uploads melden sich mit einem Hinweis und einer Zahl am Steuerungs-Button, bei Tab im Hintergrund auch als Systembenachrichtigung.
- **Sounds und Kategorien** verwalten: zurückziehen, kürzen, umbenennen, verschieben, zusammenlegen.
- **Laufschrift**: die festen Texte ändern (bis zu 10), alle Browser zeigen sie sofort.
- **Party**: Einrichtung des Musikdienstes, Füllmusik, Rausvoten, siehe [Party-Modus](#party-modus).
- **Server beenden** (mit Rückfrage).

## Party-Modus

Gäste suchen in der Ansicht **Party** nach Songs, Künstlern und Alben, wünschen sich Songs unter ihrem Nickname und stimmen für (▲) oder gegen (▼) die Wünsche der anderen. Der soundshouter führt die Warteschlange selbst und nutzt den Musikdienst nur zum Abspielen.

- Sortiert wird nach Stimmen dafür minus Stimmen dagegen, bei Gleichstand nach Zeitpunkt.
- Jeder Song steht nur einmal in der Warteschlange; ihn nochmal zu wünschen zählt als Stimme.
- Pro Nick sind höchstens `max_open_per_nick` Wünsche offen.
- **Rausvoten**: Ab einer einstellbaren Zahl Gegenstimmen fliegt ein Song aus der Warteschlange. Ein laufender Song spielt mindestens 2 Minuten und wird dann ausgeblendet.
- Während ein Sound läuft, wird die Musik leiser. Die Admin-Pause pausiert sie mit.
- **Füllmusik**: Admins merken sich Playlists und wählen eine davon aus. Sie läuft, solange niemand etwas wünscht. Ohne Füllmusik spielt Spotify entweder Ähnliches weiter (Autoplay) oder es wird still, einstellbar unter Admin > Party.
- Gespielte Songs lassen sich als CSV herunterladen und bei Spotify als private Playlist speichern.

```toml
[party]
enabled = true
provider = "spotify"     # "spotify", "cider" (Apple Music, experimentell) oder "demo"
```

Mit `provider = "demo"` lässt sich alles ohne Musikdienst ausprobieren: erfundene Songs, es wird nichts abgespielt.

Zugangsdaten trägt der Gastgeber unter **Admin > Party** ein. Sie werden verschlüsselt in der Datenbank gespeichert (ChaCha20-Poly1305, Schlüssel in `party.key` neben der `config.toml`) und nie wieder angezeigt. Es werden nie Passwörter gespeichert, nur API-Schlüssel und Tokens, die sich beim Dienst jederzeit widerrufen lassen.

> Spotify und Apple Music erlauben nur private, nicht kommerzielle Nutzung. Eine Party unter Bekannten passt, eine öffentliche Veranstaltung nicht.

![Admin > Party: Rausvoten, Einrichtung und Füllmusik](docs/screenshots/admin-party.png)

### Spotify einrichten

Braucht **Spotify Premium** des Gastgebers. Unter Admin > Party führt eine Anleitung mit Häkchen durch die Schritte:

1. **Spotify Soloist installieren**, Spotifys offiziellen Player für Linux (x86_64, aarch64, armv7, auch Raspberry Pi). Im [Soloist-Dashboard](https://developer.spotify.com/dashboard/soloist) herunterladen, z. B. nach `/usr/local/bin/soloist`. Soloist-Builds laufen 90 Tage nach dem Build-Datum ab und dürfen nicht weitergegeben werden, deshalb liefert der soundshouter ihn nicht mit.
2. **API-Key** im selben Dashboard erzeugen und unter Admin > Party eintragen. Der soundshouter startet und überwacht Soloist dann selbst. Der Key landet dabei nicht in der Prozessliste.
3. **Gerät auswählen**: einmal in der Spotify-App (Handy oder Desktop, im selben Netz) beim Lautsprecher-Symbol „Soundshouter“ wählen. Damit meldet sich Soloist mit dem Konto an.
4. **Suche**: im [Developer Dashboard](https://developer.spotify.com/dashboard) eine eigene App mit „Web API“ anlegen und Client-ID und Client-Secret eintragen. Jede Installation braucht eine eigene App.
5. Optional **Spotify-Konto verbinden** für „Als Playlist speichern“ und „Meine Playlists“: die unter Admin > Party angezeigte Redirect-URI in der App eintragen (`http://127.0.0.1:<port>/api/v1/party/spotify/callback`). Läuft der soundshouter auf einem anderen Rechner, zeigt der Browser nach dem Login einen Fehler; dann die Adresse aus der Adresszeile in das Feld unter Admin > Party kopieren.

Danach läuft alles von selbst: Der Wunsch mit den meisten Stimmen startet, wenn der vorige endet. Ein Neustart des soundshouter unterbricht die Musik nicht; Soloist läuft weiter und wird beim nächsten Start übernommen (die systemd-Unit hat dafür `KillMode=process`).

Soloist spielt über PipeWire (Fallback PulseAudio). Auf Raspberry Pi OS Lite also PipeWire installieren, dann laufen Sounds und Musik über dieselben Lautsprecher. Wer Soloist lieber selbst startet (`deploy/soloist.service`), setzt `soloist_start = false`.

### Apple Music (experimentell)

Apple bietet keinen offiziellen Weg, Apple Music auf einem Linux-Server abzuspielen. Der soundshouter kann aber [Cider](https://cidercollective.itch.io/cider) steuern, einen inoffiziellen Apple-Music-Client mit lokaler API. Einschränkungen: nur x86_64 mit grafischer Sitzung (nicht auf dem Raspberry Pi), nicht von Apple freigegeben, kann jederzeit brechen. Playlist-Export gibt es hier nicht, die CSV-Liste schon.

1. Cider installieren, mit Apple Music anmelden, unter *Settings > Connectivity* die API aktivieren und unter *Manage External Application Access* ein App-Token anlegen.
2. `provider = "cider"` setzen und das App-Token unter Admin > Party eintragen.

Auf dem Pi bleibt für Apple Music nur AirPlay mit [shairport-sync](https://github.com/mikebrady/shairport-sync), ohne gemeinsame Warteschlange.

## Konfiguration

Beim ersten Start entstehen diese Dateien. Vorhandene Dateien werden bei Updates nicht überschrieben, neue Einstellungen haben Standardwerte.

| Datei | Inhalt |
| --- | --- |
| `~/.config/soundshouter/config.toml` | Einstellungen (siehe unten) |
| `~/.config/soundshouter/rumqttd.toml` | MQTT-Broker: Adresse, Port, Logins |
| `~/.config/soundshouter/Rocket.toml` | Datenbank-Anbindung des Webservers |
| `~/.config/soundshouter/log4rs.yml` | Logging |
| `~/.config/soundshouter/party.key` | Schlüssel für die gespeicherten Zugangsdaten (Party-Modus) |
| `~/.local/share/soundshouter/` | Datenbank, Sounds, wartende Uploads |
| `~/.local/share/soundshouter/*.json` | Mischpult, Laufschrift-Texte, Party-Einstellungen aus der Web-App |

Die wichtigsten Abschnitte der `config.toml`. Alle sind optional, gezeigt sind die Standardwerte; `0` schaltet ein Limit ab.

```toml
[api]                       # wo die Web-App lauscht (Standard 127.0.0.1:8000)
address = "0.0.0.0"
port = 8000
# ip_header = "X-Real-IP"   # nur hinter einem Reverse Proxy

[admin]
secret = ""

[limits]                    # pro Client-Adresse
play_interval_ms = 150      # Mindestabstand zwischen zwei SHOUTs
upload_interval_secs = 5
max_pending_uploads = 50
admin_max_failures = 5
admin_lock_secs = 60

[player]                    # gilt für alles, was abgespielt wird, auch über MQTT
max_concurrent = 8          # gleichzeitig laufende Sounds
max_per_second = 5          # neue Sounds pro Sekunde (kurzzeitig das Doppelte)

[upload]
max_seconds = 30
max_bytes = 10485760

[party]
enabled = false
provider = "spotify"        # "spotify", "cider" oder "demo"
max_open_per_nick = 3
downvote_threshold = 3      # Gegenstimmen zum Rausvoten (0 = aus), auch in der Web-App änderbar
duck_percent = 35           # Musik in Prozent, während ein Sound läuft, auch im Mischpult
autoplay = true             # ohne Wünsche und Füllmusik: Spotify-Autoplay (false = Stille)
soloist_start = true        # soundshouter startet Soloist selbst
soloist_bin = "soloist"     # Pfad oder Name im PATH
soloist_device = "Soundshouter"
soloist_ws = "ws://127.0.0.1:9090"
cider_url = "http://127.0.0.1:10767"
cider_storefront = "de"
```

Weitere Abschnitte sind in der erzeugten `config.toml` beschrieben.

## Netzwerk und Sicherheit

### Im Netzwerk erreichbar machen

Standardmäßig lauscht die Web-App nur auf `127.0.0.1`. Für das LAN in der `config.toml` `[api] address = "0.0.0.0"` setzen (oder `ROCKET_ADDRESS=0.0.0.0`).

Diese Ports braucht der soundshouter, falls eine Firewall (z. B. ufw) läuft:

| Port | Wofür |
| --- | --- |
| 8000/tcp | Web-App und API |
| 1883/tcp | MQTT, nur für Hardware-Buttons |
| 5353/udp und ein zufälliger TCP-Port | Spotify Soloist: damit die Spotify-Apps das Gerät „Soundshouter“ finden |

Weil Soloist seinen TCP-Port bei jedem Start neu wählt, ist es am einfachsten, das Heimnetz freizugeben, z. B. `sudo ufw allow from 192.168.0.0/24`.

### Hinter einem Reverse Proxy

Die Limits gelten pro Client-Adresse. Hinter einem Proxy (z. B. Caddy oder nginx für TLS) kommen alle Anfragen von dessen Adresse. Dann den Header nennen, in dem der Proxy die echte Adresse mitschickt (`[api] ip_header = "X-Real-IP"`). Ohne Proxy darf das nicht gesetzt sein, sonst kann jeder Client seine Adresse fälschen. Der Proxy muss Server-Sent Events (`/api/v1/events`) und WebSockets unter `/api/v1/` durchreichen.

## MQTT und Hardware-Buttons

Der eingebettete Broker lauscht auf `0.0.0.0:1883`. Ein Gerät spielt einen Sound, indem es dessen ID als Text auf das Queue-Topic sendet:

```bash
mosquitto_pub -h <server> -t soundshouter/queue -m 42
```

Das Topic steht unter `[queue] topic` in der `config.toml`, die IDs zeigt `soundshouter list jsonl` oder `/api/v1/sounds`.

Der Broker ist absichtlich offen, damit Buttons ohne Einrichtung funktionieren. Absichern lässt er sich so:

1. **Login verlangen**: In `rumqttd.toml` Benutzer anlegen und dem Server selbst einen davon geben.

   ```toml
   # rumqttd.toml
   [v4.1.connections.auth]
   soundshouter = "ein-langes-passwort"
   button1 = "noch-ein-passwort"
   ```

   ```toml
   # config.toml
   [queue]
   username = "soundshouter"
   password = "ein-langes-passwort"
   ```

   Das Passwort geht unverschlüsselt über das Netz, schützt also vor Spaßvögeln, nicht vor Mitlesern.
2. **Player-Limits** (`[player]`) begrenzen, was ein Client anrichten kann, egal wie er sendet. Sie sind immer aktiv.
3. **Pause** in der Admin-Steuerung stoppt alles sofort, auch Nachrichten direkt an den Broker.
4. **Netzwerk einschränken**: `listen` in `rumqttd.toml` auf eine bestimmte Schnittstelle setzen (z. B. ein eigenes WLAN für die Buttons) oder Port 1883 per Firewall nur für die Geräte freigeben.

Die Metrik-Konsole des Brokers (Port 3030) ist bei neuen Installationen nur lokal erreichbar. In älteren `rumqttd.toml` ggf. `[console] listen` von `0.0.0.0:3030` auf `127.0.0.1:3030` stellen.

## Sichern und Aktualisieren

- `soundshouter backup <ordner>` kopiert Datenbank und Sounddateien, auch im laufenden Betrieb.
- `party.key` liegt bei der Konfiguration, nicht in der Sicherung. Ohne ihn müssen die Zugangsdaten des Party-Modus neu eingetragen werden.
- Zum Aktualisieren das [Installationsskript](#installationsskript-debian-raspberry-pi-os-ubuntu-) erneut ausführen oder das neue Binary über das alte kopieren und den Dienst neu starten. Die Datenbank wird beim Start automatisch auf den neuen Stand gebracht; die Musik läuft dabei weiter.

## Fehlersuche

| Problem | Lösung |
| --- | --- |
| Andere Rechner erreichen die Web-App nicht | `[api] address = "0.0.0.0"` setzen und Port 8000 in der Firewall freigeben |
| Admin: „Admin-Funktionen sind aus“ | `[admin] secret` in der `config.toml` setzen und den Server neu starten |
| Kein Ton, Status „kein Audiogerät“ | ALSA-Gerät prüfen (`aplay -l`); als systemd-Dienst als der Benutzer laufen lassen, dem das Audiogerät gehört |
| Spotify-App zeigt „Soundshouter“ nicht | Firewall: Heimnetz freigeben (siehe oben). Mac/iPhone: unter *Datenschutz > Lokales Netzwerk* Spotify erlauben. Gleiches WLAN, kein VPN |
| Admin > Party: „Soloist läuft, ist aber nicht angemeldet“ | In der Spotify-App einmal das Gerät „Soundshouter“ auswählen |
| Admin > Party: „Build abgelaufen“ | Neue Soloist-Version herunterladen, über die alte kopieren, „Soloist neu starten“ |
| Musik läuft weiter, obwohl niemand etwas wünscht | Das ist Spotify-Autoplay; unter Admin > Party > Füllmusik auf „Stille“ stellen |

## Entwicklung

```bash
make test   # Web-App (vitest), Build, Server (cargo test)
make e2e    # Browser-Tests (Playwright) gegen den echten Server
make build  # Release-Build
```

Die Browser-Tests brauchen kein Audiogerät: ALSA spielt ins Null-Device, der Party-Modus läuft mit dem Demo-Provider. `E2E_AUDIO=1 make e2e` nutzt das echte Gerät. Die Musikdienste (Spotify Web API, Soloist, Cider) sind in den Tests nachgebaut.

Web-App mit Hot Reload neben einem laufenden Server:

```bash
soundshouter/target/debug/soundshouter serve    # Terminal 1
cd soundshouter-vite-webapp && npm run dev      # Terminal 2, leitet /api an Port 8000 weiter
```

Die CI (`.github/workflows/ci.yml`) führt bei jedem Push und Pull Request alle Tests aus und baut die Binaries für `x86_64` und `aarch64` (`ci/build-release.sh`). Ein Tag `v1.2.3` erzeugt ein Release mit beiden Archiven.

### Aufbau

```
soundshouter/               Server (Rust): Rocket-API, rumqttd-Broker, Audio-Player (rodio), SQLite (Diesel)
  src/party/                Party-Modus: Warteschlange, Abspiel-Engine, Provider (Soloist, Cider, Demo)
soundshouter-vite-webapp/   Web-App (Vue 3, Vite, Tailwind), wird in den Server eingebettet
deploy/                     Installationsskript, systemd-Units (soundshouter, Spotify Soloist)
ci/                         Build-Skript für die Release-Binaries
```

Ein `POST /api/v1/play/<id>` legt die ID auf das MQTT-Topic, der Audio-Player im selben Prozess spielt sie ab; externe MQTT-Clients nehmen denselben Weg. Live-Ereignisse (Shouts, Party, Pause) gehen per Server-Sent Events an die Browser (`/api/v1/events`). Die Party-Engine fragt den Player jede Sekunde nach dem Stand, startet den nächsten Song und regelt die Lautstärke; die Provider stecken hinter dem Trait `MusicProvider`.

Die vollständige API ist unter `/swagger-ui/` dokumentiert.
