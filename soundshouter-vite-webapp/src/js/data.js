import { ref } from "vue"

export const sounds = ref([])
export const subcategories = ref([])
export const categories = ref([])

import axios from './axios'
import { nickHeaders } from './nick.js'
import { loadFailed, shoutFailed } from './status.js'

// The API returns at most 1000 entries per request (default 10), so lists are
// fetched page by page until a page comes back incomplete.
export const PAGE_SIZE = 1000
const MAX_PAGES = 1000 // safety net against a misbehaving server

export async function fetchAll(path) {
    const all = []
    for (let page = 0; page < MAX_PAGES; page++) {
        const skip = page * PAGE_SIZE
        const url = skip ? `${path}?limit=${PAGE_SIZE}&skip=${skip}` : `${path}?limit=${PAGE_SIZE}`
        const response = await axios.get(url)
        all.push(...response.data)
        if (response.data.length < PAGE_SIZE) break
    }
    return all
}

// a list could not be loaded: the app shows a hint with a button to try again
function loadError(error) {
    console.error(error)
    loadFailed.value = true
}

export function getSounds() {
    return fetchAll('/api/v1/sounds')
        .then(function (data) {
            sounds.value.length = 0 // reloads (e.g. after an approval) replace the list
            sounds.value.push(...data)
            filterSounds("", sounds)
        })
        .catch(loadError)
}

export function getCategories() {
    return fetchAll('/api/v1/categories')
        .then(function (data) {
            categories.value = data
        })
        .catch(loadError)
}

export function getSubcategories() {
    return fetchAll('/api/v1/subcategories')
        .then(function (data) {
            subcategories.value = data
        })
        .catch(loadError)
}

export const soundsFiltered = ref([])
export const categoriesFiltered = ref([])
export const subcategoriesFiltered = ref([])
export const sideBarState = ref(true)

export function changeSideBatState() {
    if (sideBarState.value === true) {
        sideBarState.value = false
    }
    else {
        sideBarState.value = true
    }
}

export function filterSounds(filter) {
    soundsFiltered.value.length = 0
    for (let i = 0; i < sounds.value.length; i++) {
        let sound = sounds.value[i];
        if (sound && sound.name && sound.name.includes(filter)) {
            soundsFiltered.value.push(sound);
        }
    }
}

export function filterSubCategories(id, e) {
    subcategoriesFiltered.value.length = 0
    for (var i = 0; i < subcategories.value.length; i++) {
        if (id === subcategories.value[i].category_id) {
            subcategoriesFiltered.value.push(subcategories.value[i])
        }
    }

    soundsFiltered.value.length = 0
    for (var i = 0; i < sounds.value.length; i++) {
        if (id === sounds.value[i].category_id) {
            soundsFiltered.value.push(sounds.value[i])
        }
    }
}

export function filterSoundsBySubCatergorie(id, e) {
    soundsFiltered.value.length = 0
    for (var i = 0; i < sounds.value.length; i++) {
        if (id === sounds.value[i].subcategory_id) {
            soundsFiltered.value.push(sounds.value[i])
        }
    }
}

/** Plays a sound on the server. Resolves to true if it was accepted; failures are shown to the user. */
export function shoutNow(id, e) {
    return axios.post('/api/v1/play/'+id, null, { headers: nickHeaders() })
      .then(() => true)
      .catch(function (error) {
        shoutFailed(id, error)
        return false
      })
}

// import axios from './axios';  // Import the Axios instance you configured

import { favorites } from './favorites.js'

export function filterFavorites() {
    soundsFiltered.value.length = 0
    for (var i = 0; i < sounds.value.length; i++) {
        if (favorites.value.includes(sounds.value[i].id)) {
            soundsFiltered.value.push(sounds.value[i])
        }
    }
}

/** Loads sounds, categories and subcategories again (e.g. after an approval). */
export function reloadAll() {
    loadFailed.value = false
    return Promise.all([getSounds(), getCategories(), getSubcategories()])
}
