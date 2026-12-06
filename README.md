# soundshouter - play sounds whenever needed

Wer kennt das nicht - Du sitzt mit deinen Dudes bei einer gepflegten Partie Mensch-Ärgere-Dich, Du rasierst gerade zwei gegnerische Spielfiguren übern Rasen, und denkst Dir "ULTRAKILL". Wenn jetzt der zugehörige Sound in klassischer Quake 3 Manier aus den Lautsprechern käme, um deinen Sieg zu zementieren - ein Traum würde in Erfüllung gehen! Gut, dass wir hier den soundshouter mit genau dieser Funktionalität entwickeln.

# Features

* **Playback lokaler Sounddateien** über die Lautsprecher am Server, optimiert für kurze Sequenzen. Mehrere Sounds dürfen sich überlagern.
* **Automatisches Einlesen**: Ordnerstruktur mit Audiodateien (mp3/ogg/wav/flac) vorlegen, der soundshouter macht daraus Kategorien und Unterkategorien.
* **Web-App** (im Server eingebettet): Suche, Kategorien, Favoriten, Live-Ticker, Nicknames und Bestenliste.
* **Uploads mit Freigabe**: Jeder kann Sounds hochladen und zuschneiden, ein Admin gibt sie frei oder lehnt sie ab. Admins können Sounds zurückziehen, kürzen, umsortieren und Kategorien verwalten.
* **Admin-Steuerung**: Wiedergabe pausieren und fortsetzen, Server beenden.
* **MQTT-Queue**: Der eingebettete Broker nimmt Sound-IDs entgegen, z. B. von Hardware-Buttons (ESP32 und Ähnliches).
* **Party-Modus**: Gäste wünschen sich per Nickname Songs von Spotify (oder experimentell Apple Music) und voten, der soundshouter spielt die Warteschlange ab und senkt die Musik, wenn ein Sound kommt.
* **Spiele**: ein verstecktes Jump'n'Run (Logo fünfmal antippen oder Konami-Code) und "Kellerkind".

Eingabemethoden:
* [x] Web-Interface (click button to play sound)
* [x] MQTT (Sound-ID auf das Queue-Topic senden)
* [ ] Bedienfenster

# Installation

## Fertiges Binary

Die CI baut für jeden Stand Binaries für Intel/AMD (`x86_64`) und ARM (`aarch64`, Raspberry Pi 3/4/5 mit 64-Bit-System). Sie liegen als Artefakte am jeweiligen Lauf unter *Actions* und bei getaggten Versionen unter *Releases*.

Die Binaries brauchen nur glibc ab 2.28 und ALSA (`libasound.so.2`). Das haben Debian ab 10, Ubuntu ab 20.04, Raspberry Pi OS ab Buster, Fedora, Arch und alle anderen gängigen Distributionen mit Sound. SQLite ist einkompiliert.

```bash
tar xzf soundshouter-*-linux-*.tar.gz
cd soundshouter-*/
./soundshouter import <sounds ordner>
./soundshouter serve
```

## Selbst bauen

Benötigt werden [Rust](https://rustup.rs/), [Node.js mit npm](https://docs.npmjs.com/downloading-and-installing-node-js-and-npm) und die Entwicklerpakete für ALSA und SQLite 3:

* Debian/Ubuntu/Raspberry Pi OS: `libasound2-dev libsqlite3-dev pkg-config`
* Fedora: `alsa-lib-devel sqlite-devel`
* Arch: `alsa-lib sqlite`

```bash
make build    # baut erst die Web-App, dann den Server (der sie einbettet)
soundshouter/target/release/soundshouter serve
```

Die Reihenfolge ist wichtig: Der Server bettet `soundshouter-vite-webapp/dist` beim Kompilieren ein.

# Benutzung

```bash
soundshouter import <ordner>   # Sounds einlesen: <Kategorie>/[<Unterkategorie>/]<name>.wav
soundshouter serve             # API, Web-App, MQTT-Broker und Audio-Player starten
soundshouter list paths        # alle Sounds auflisten (oder: list jsonl)
soundshouter backup <ordner>   # Datenbank und Sounddateien sichern, auch im laufenden Betrieb
soundshouter config --data-dir # Datenordner anzeigen
soundshouter reset             # Datenbank und Sounds löschen (--include-config: auch die Konfiguration)
```

Nach `serve` läuft die Web-App auf <http://127.0.0.1:8000>, die API-Dokumentation auf `/swagger-ui/`.

## Als Dienst (systemd)

`deploy/soundshouter.service` ist eine User-Unit, die Schritte stehen in der Datei. Kurz:

```bash
cp soundshouter ~/.local/bin/
cp deploy/soundshouter.service ~/.config/systemd/user/
systemctl --user enable --now soundshouter
loginctl enable-linger "$USER"
```

# Konfiguration

Beim ersten Start entstehen vier Dateien in `~/.config/soundshouter/`:

| Datei | Inhalt |
| --- | --- |
| `config.toml` | Einstellungen des soundshouter (siehe unten) |
| `rumqttd.toml` | MQTT-Broker: Adresse, Port, Logins |
| `Rocket.toml` | Datenbank-Anbindung des Webservers |
| `log4rs.yml` | Logging |

Daten (Datenbank, Sounds, wartende Uploads) liegen in `~/.local/share/soundshouter/`. Vorhandene Dateien werden bei Updates nicht überschrieben. Neue Abschnitte sind optional und haben Standardwerte.

## Im Netzwerk erreichbar machen

Standardmäßig lauscht die Web-App nur auf `127.0.0.1`. Für das LAN in `config.toml`:

```toml
[api]
address = "0.0.0.0"
port = 8000
```

(`ROCKET_ADDRESS=0.0.0.0` als Umgebungsvariable geht weiterhin.)

## Admin

Es gibt keine Benutzerverwaltung. Admins weisen sich in der Web-App unter *Admin* mit einem Secret aus:

```toml
[admin]
secret = "..."   # lang und zufällig, z. B. aus: openssl rand -hex 24
```

Ohne Secret sind alle Admin-Funktionen aus. Nach fünf falschen Versuchen ist die Adresse eine Minute gesperrt.

Admins können Uploads freigeben oder ablehnen, Sounds und Kategorien verwalten, die Bestenliste bereinigen, die **Wiedergabe pausieren und fortsetzen** und den **Server beenden**. Während der Pause wird nichts abgespielt, auch nicht über MQTT; laufende Sounds brechen sofort ab.

## Limits

Alle Werte sind optional, gezeigt sind die Standardwerte. `0` schaltet ein Limit ab.

```toml
[limits]                    # pro Client-Adresse
play_interval_ms = 150      # Mindestabstand zwischen zwei SHOUTs
upload_interval_secs = 5    # Mindestabstand zwischen zwei Uploads
max_pending_uploads = 50    # so viele Uploads dürfen auf Freigabe warten
admin_max_failures = 5      # falsche Admin-Secrets bis zur Sperre
admin_lock_secs = 60

[player]                    # gilt für alles, was abgespielt wird, auch über MQTT
max_concurrent = 8          # gleichzeitig laufende Sounds
max_per_second = 5          # neue Sounds pro Sekunde (kurzzeitig das Doppelte)

[upload]
max_seconds = 30
max_bytes = 10485760
```

Weitere Abschnitte (`[treff]`, `[leaderboard]`) sind in der erzeugten `config.toml` beschrieben.

## MQTT und Hardware-Buttons

Der eingebettete Broker lauscht auf `0.0.0.0:1883` und ist damit im Netzwerk erreichbar. Ein Gerät spielt einen Sound, indem es dessen ID als Text auf das Queue-Topic sendet:

```bash
mosquitto_pub -h <server> -t soundshouter/queue -m 42
```

Das Topic steht unter `[queue] topic` in der `config.toml`. Die IDs zeigt `soundshouter list jsonl` oder `/api/v1/sounds`.

Der Broker ist absichtlich offen. Wer ihn absichern will, hat diese Möglichkeiten:

1. **Login verlangen.** In `rumqttd.toml` Benutzer anlegen und dem Server selbst einen davon geben:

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

   Danach nimmt der Broker nur noch angemeldete Clients an. Das Passwort geht unverschlüsselt über das Netz, schützt also vor Spaßvögeln, nicht vor Mitlesern.
2. **Player-Limits** (`[player]`, siehe oben) begrenzen, was ein Client anrichten kann, egal wie er sendet. Sie sind immer aktiv.
3. **Pause** in der Admin-Ansicht stoppt alles sofort, auch Nachrichten direkt an den Broker.
4. **Netzwerk einschränken**: `listen` in `rumqttd.toml` auf die Adresse einer bestimmten Schnittstelle setzen (z. B. ein eigenes WLAN für die Buttons) oder Port 1883 per Firewall nur für die Geräte freigeben.

Die Metrik-Konsole des Brokers (Port 3030) ist bei neuen Installationen nur lokal erreichbar. Bestehende `rumqttd.toml` bleiben unverändert: dort ggf. `[console] listen` von `0.0.0.0:3030` auf `127.0.0.1:3030` stellen.

## Hinter einem Reverse Proxy

Die Limits gelten pro Client-Adresse. Hinter einem Proxy (z. B. Caddy oder nginx für TLS) kommen alle Anfragen von dessen Adresse. Dann den Header nennen, in dem der Proxy die echte Adresse mitschickt:

```toml
[api]
ip_header = "X-Real-IP"
```

Ohne Proxy darf das nicht gesetzt sein, sonst kann jeder Client seine Adresse fälschen und die Limits umgehen. Der Proxy muss SSE (`/api/v1/events`) und WebSockets (`/api/v1/treff/ws`) durchreichen.

## Party-Modus

Die Gäste suchen in der Web-App unter **Party** nach Songs, wünschen sie sich unter ihrem Nickname und voten für die Wünsche der anderen. Der soundshouter führt die Warteschlange selbst (meiste Votes zuerst, dann wer zuerst gefragt hat) und benutzt den Musikdienst nur als Abspieler. Regeln: jeder Song nur einmal in der Warteschlange (nochmal wünschen zählt als Vote), höchstens `max_open_per_nick` offene Wünsche pro Nick. Während ein Sound läuft, wird die Musik auf `duck_percent` Prozent abgesenkt; die Admin-Pause pausiert die Musik mit. Admins können Songs überspringen und Wünsche löschen. Gespielte Songs lassen sich als CSV herunterladen und bei Spotify als private Playlist speichern.

```toml
[party]
enabled = true
provider = "spotify"          # "spotify", "cider" (Apple Music, experimentell) oder "demo"
max_open_per_nick = 3
duck_percent = 35
fallback_playlist = "spotify:playlist:..."   # läuft, wenn niemand etwas wünscht (optional)
```

Mit `provider = "demo"` lässt sich alles ohne Musikdienst ausprobieren (erfundene Songs, es wird nichts abgespielt).

Zugangsdaten trägt der Gastgeber unter **Admin > Party** ein. Sie werden verschlüsselt in der Datenbank gespeichert (ChaCha20-Poly1305, Schlüssel in `party.key` neben der `config.toml`) und nie wieder angezeigt. Es werden nie Passwörter gespeichert, nur API-Schlüssel und Tokens, die sich beim Dienst jederzeit widerrufen lassen. Ohne `party.key` (z. B. nach einem Restore nur der Datenbank) müssen sie neu eingetragen werden.

Rechtliches in Kurzform: Spotify und Apple Music erlauben nur private, nicht kommerzielle Nutzung. Eine Party unter Bekannten passt, eine öffentliche Veranstaltung nicht.

### Spotify

Braucht **Spotify Premium** des Gastgebers.

1. **Spotify Soloist** installieren, Spotifys offiziellen Player für Linux (x86_64, aarch64, armv7, auch Raspberry Pi): [developer.spotify.com/documentation/soloist](https://developer.spotify.com/documentation/soloist/tutorials/getting-started), z. B. nach `/usr/local/bin/soloist`. Soloist-Builds laufen 90 Tage nach dem Build-Datum ab und dürfen nicht weitergegeben werden, deshalb liefert der soundshouter ihn nicht mit.
2. Im [Soloist-Dashboard](https://developer.spotify.com/dashboard/soloist) einen API-Key erzeugen und unter **Admin > Party** eintragen. Der soundshouter startet und überwacht Soloist dann selbst (`soloist_start = true`, Standard): Er gibt den Key per `soloist setup-api-key` über stdin weiter, damit er nicht in der Prozessliste steht, startet Soloist nach Abstürzen neu und meldet einen abgelaufenen Build. Den Zustand und die letzten Meldungen zeigt Admin > Party. Soloist spielt über PipeWire (Fallback PulseAudio); auf Raspberry Pi OS Lite also PipeWire installieren.
3. Einmalig in der Spotify-App (Handy oder Desktop) beim Lautsprecher-Symbol das Gerät "Soundshouter" auswählen. Damit meldet sich Soloist mit dem Konto an; das lässt sich bei Spotify nicht anders lösen.
4. Für die Suche im [Developer Dashboard](https://developer.spotify.com/dashboard) eine eigene App anlegen (Web API) und Client-ID und Client-Secret unter **Admin > Party** eintragen. Jede Installation braucht eine eigene App: Spotify vergibt keine gemeinsamen Zugänge mehr.
5. Optional, für **Als Playlist speichern**: in der App die Redirect-URI eintragen, die unter Admin > Party angezeigt wird (`http://127.0.0.1:<port>/api/v1/party/spotify/callback`; Spotify erlaubt ohne HTTPS nur 127.0.0.1), dann **Spotify-Konto verbinden**. Läuft der soundshouter auf einem anderen Rechner (Pi), zeigt der Browser nach dem Login einen Fehler: die Adresse aus der Adresszeile in das Feld unter Admin > Party kopieren. Gespeichert wird nur das Refresh-Token.

Abgespielt wird von selbst: Sobald Soloist angemeldet ist, läuft der Wunsch mit den meisten Votes. Mit **Musik stoppen / Musik starten** (Admin > Party und im Party-Tab für Admins) hält der Gastgeber die Musik an, ohne den soundshouter zu pausieren; Wünsche werden weiter gesammelt.

Ein Neustart des soundshouter unterbricht die Musik nicht: Soloist läuft in einer eigenen Sitzung weiter und wird beim nächsten Start übernommen, der laufende Wunsch zählt weiter. Die systemd-Unit hat dafür `KillMode=process`. Die Einstellungen des Mischpults (Admin: Haupt-, Sound- und Musiklautstärke, wie stark die Musik bei Sounds leiser wird) liegen in `mixer.json` neben der Datenbank.

Soll Soloist lieber getrennt laufen (z. B. mit `deploy/soloist.service`), `soloist_start = false` setzen und Soloist mit `--ws 127.0.0.1:9090` starten.

### Apple Music (experimentell)

Apple bietet keinen offiziellen Weg, Apple Music auf einem Linux-Server abzuspielen. Der soundshouter kann aber [Cider](https://cidercollective.itch.io/cider) steuern, einen inoffiziellen Apple-Music-Client mit lokaler API. Einschränkungen: nur x86_64 mit grafischer Sitzung (nicht auf dem Raspberry Pi), nicht von Apple freigegeben, kann jederzeit brechen. Gesucht wird über Ciders Zugang mit dem Login des Gastgebers, ein Apple-Developer-Konto ist nicht nötig. Playlist-Export gibt es hier nicht, die CSV-Liste schon.

1. Cider installieren, mit Apple Music anmelden, unter *Settings > Connectivity* die API aktivieren und unter *Manage External Application Access* ein App-Token anlegen.
2. `provider = "cider"` setzen (ggf. `cider_url`, Standard `http://127.0.0.1:10767`, und `cider_storefront`, Standard `de`) und das App-Token unter **Admin > Party** eintragen.

Auf dem Pi bleibt für Apple Music nur AirPlay mit [shairport-sync](https://github.com/mikebrady/shairport-sync): Der Pi wird zum AirPlay-Lautsprecher, die Gäste streamen vom iPhone, eine gemeinsame Warteschlange gibt es dabei nicht.

# Entwicklung

```bash
make test   # Tests der Web-App (vitest), Build, Tests des Servers (cargo test)
make e2e    # Browser-Tests (Playwright) gegen den echten Server
```

Die Browser-Tests brauchen kein Audiogerät: ALSA spielt ins Null-Device. `E2E_AUDIO=1 make e2e` nutzt das echte.

Web-App mit Hot Reload neben einem laufenden Server:

```bash
soundshouter/target/debug/soundshouter serve    # Terminal 1
cd soundshouter-vite-webapp && npm run dev      # Terminal 2, leitet /api an Port 8000 weiter
```

Die CI (`.github/workflows/ci.yml`) führt bei jedem Push und Pull Request alle Tests aus und baut die Binaries für `x86_64` und `aarch64` (`ci/build-release.sh`). Ein Tag `v1.2.3` erzeugt ein Release mit beiden Archiven.

## Aufbau

```
soundshouter/               Server (Rust): Rocket-API, rumqttd-Broker, Audio-Player (rodio), SQLite (Diesel)
soundshouter-vite-webapp/   Web-App (Vue 3, Vite, Tailwind), wird in den Server eingebettet
deploy/                     systemd-Units (soundshouter, Spotify Soloist)
ci/                         Build-Skript für die Release-Binaries
```

Ein `POST /api/v1/play/<id>` legt die ID auf das MQTT-Topic, der Audio-Player im selben Prozess spielt sie ab. Externe MQTT-Clients nehmen denselben Weg.

Der Party-Modus liegt in `soundshouter/src/party/`: Warteschlange in SQLite (`store.rs`), Abspiel-Logik (`engine.rs`, fragt den Player jede Sekunde, startet den nächsten Song, Ducking), Provider hinter dem Trait `MusicProvider` (`soloist.rs` + `spotify_web.rs`, `cider.rs`, `demo.rs`), verschlüsselte Zugangsdaten (`secrets.rs`).
