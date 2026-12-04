// Searchable choice of category / subcategory (logic of components/CategoryCombo.vue).

/** lower case, umlauts and accents folded (ä → a, ß → ss), for "contains" matching */
export function fold(s) {
  return String(s ?? '').toLowerCase().replace(/ß/g, 'ss').normalize('NFD').replace(/[̀-ͯ]/g, '').trim()
}

/** options whose label contains the query (all if empty); exact matches first */
export function filterOptions(options, query) {
  const q = fold(query)
  if (!q) return options
  const hits = options.filter(o => fold(o.label).includes(q))
  return hits.sort((a, b) => (fold(b.label) === q) - (fold(a.label) === q))
}

/** true if no option is exactly the typed text, so "+ Neu anlegen" is offered */
export function offersNew(options, query) {
  const q = fold(query)
  return q !== '' && !options.some(o => fold(o.value) === q || fold(o.label) === q)
}

export function categoryOptions(categories) {
  return categories.map(c => ({ key: 'c' + c.id, label: c.name, value: c.name, icon: c.name }))
}

/**
 * Subcategories of the chosen category; without a category all subcategories as
 * "Kategorie > Unterkategorie" (choosing one sets both).
 */
export function subcategoryOptions(categories, subcategories, categoryName) {
  const q = fold(categoryName)
  if (q) {
    const cat = categories.find(c => fold(c.name) === q)
    return cat ? subcategories.filter(s => s.category_id === cat.id)
      .map(s => ({ key: 's' + s.id, label: s.name, value: s.name, icon: cat.name })) : []
  }
  return subcategories.map(s => {
    const cat = categories.find(c => c.id === s.category_id)
    return cat ? { key: 's' + s.id, label: `${cat.name} > ${s.name}`, value: s.name, category: cat.name, icon: cat.name } : null
  }).filter(Boolean)
}
