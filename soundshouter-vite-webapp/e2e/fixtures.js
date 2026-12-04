// Sound files imported into the test database: <category>/[<subcategory>/]<name>.wav
export const SOUND_FILES = [
  { path: 'Movies/StarWars/vader.wav', seconds: 1.0 },
  { path: 'Movies/StarWars/yoda.wav', seconds: 0.5 },
  { path: 'Movies/intro.wav', seconds: 2.0 },
  { path: 'Games/Doom/shotgun.wav', seconds: 0.25 },
  { path: 'Games/coin.wav', seconds: 0.5 },
]

export const ALL_NAMES = ['vader', 'yoda', 'intro', 'shotgun', 'coin']
export const TOPIC = 'e2e/queue'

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
