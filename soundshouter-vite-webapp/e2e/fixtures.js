// Sound files imported into the test database: <category>/[<subcategory>/]<name>.wav
export const SOUND_FILES = [
  { path: 'Movies/StarWars/vader.wav', seconds: 1.0 },
  { path: 'Movies/StarWars/yoda.wav', seconds: 0.5 },
  { path: 'Movies/intro.wav', seconds: 2.0 },
  { path: 'Games/Doom/shotgun.wav', seconds: 0.25 },
  { path: 'Games/coin.wav', seconds: 0.5 },
  // 10 more categories, so the sidebar must show more than the API default of 10
  ...Array.from({ length: 10 }, (_, i) => ({ path: `Extra${String(i).padStart(2, '0')}/extra${i}.wav`, seconds: 0.1 })),
]

export const ALL_NAMES = ['vader', 'yoda', 'intro', 'shotgun', 'coin', ...Array.from({ length: 10 }, (_, i) => `extra${i}`)]
export const ALL_CATEGORIES = ['Games', 'Movies', ...Array.from({ length: 10 }, (_, i) => `Extra${String(i).padStart(2, '0')}`)]
export const TOPIC = 'e2e/queue'
export const ADMIN_SECRET = 'e2e-admin-secret'

/** Silent mono 16 bit PCM WAV (so a running audio player stays quiet). */
export function silentWav(seconds, sampleRate = 8000) {
  const n = Math.round(seconds * sampleRate)
  const buf = Buffer.alloc(44 + n * 2)
  buf.write('RIFF', 0)
  buf.writeUInt32LE(36 + n * 2, 4)
  buf.write('WAVEfmt ', 8)
  buf.writeUInt32LE(16, 16)
  buf.writeUInt16LE(1, 20) // PCM
  buf.writeUInt16LE(1, 22) // mono
  buf.writeUInt32LE(sampleRate, 24)
  buf.writeUInt32LE(sampleRate * 2, 28)
  buf.writeUInt16LE(2, 32)
  buf.writeUInt16LE(16, 34)
  buf.write('data', 36)
  buf.writeUInt32LE(n * 2, 40)
  return buf
}

/** Mono 16 bit PCM WAV with an audible-shaped (but quiet) sweep, for the upload tests. */
export function toneWav(seconds, sampleRate = 8000) {
  const n = Math.round(seconds * sampleRate)
  const buf = silentWav(seconds, sampleRate)
  for (let i = 0; i < n; i++) {
    const t = i / sampleRate
    const env = Math.min(1, t * 8) * Math.min(1, (seconds - t) * 8) * (0.4 + 0.6 * Math.abs(Math.sin(t * 3)))
    buf.writeInt16LE(Math.round(Math.sin(2 * Math.PI * (220 + 200 * t) * t) * 1200 * env), 44 + i * 2)
  }
  return buf
}
