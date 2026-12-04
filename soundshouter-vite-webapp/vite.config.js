import { defineConfig } from 'vite'
import vue from '@vitejs/plugin-vue'

// https://vite.dev/config/
export default defineConfig({
  plugins: [vue()],
  server: {
    // `npm run dev` next to a running `soundshouter serve` (default port 8000)
    proxy: {
      '/api': { target: process.env.SOUNDSHOUTER_API ?? 'http://127.0.0.1:8000', ws: true },
    },
  },
  test: {
    environment: 'jsdom',
    include: ['tests/**/*.test.js'],
  },
})
