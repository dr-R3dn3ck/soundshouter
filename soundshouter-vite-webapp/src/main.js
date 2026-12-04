import { createApp } from 'vue'
// fonts of the megalaessig design system, bundled so the app also works offline at a LAN
import '@fontsource/unbounded/latin-900.css'
import '@fontsource/space-grotesk/latin-400.css'
import '@fontsource/space-grotesk/latin-500.css'
import '@fontsource/space-grotesk/latin-700.css'
import '@fontsource/jetbrains-mono/latin-400.css'
import '@fontsource/jetbrains-mono/latin-700.css'
import './style.css'
import App from './App.vue'
import { installUpdateReload } from './js/update.js'

installUpdateReload()

createApp(App).mount('#app')
