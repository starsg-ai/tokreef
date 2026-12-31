import { useEffect, useState, useSyncExternalStore } from 'react'
import { DEFAULT_PRIMARY, hexToRgb } from '../theme'

/** Default browser tab title / brand name when none is configured. */
export const DEFAULT_TITLE = 'TokReef'

// Module-level store: single source of truth for the runtime primary color.
let currentPrimary = DEFAULT_PRIMARY
const listeners = new Set<(c: string) => void>()

/** Apply a primary color: inject CSS variables and notify subscribers. */
export function applyPrimary(color: string) {
  currentPrimary = color
  const { r, g, b } = hexToRgb(color)
  const root = document.documentElement
  root.style.setProperty('--tokreef-primary', color)
  root.style.setProperty('--tokreef-primary-rgb', `${r}, ${g}, ${b}`)
  listeners.forEach(l => l(color))
}

const titleListeners = new Set<() => void>()

function subscribeTitle(listener: () => void) {
  titleListeners.add(listener)
  return () => { titleListeners.delete(listener) }
}

export function useSiteTitle() {
  return useSyncExternalStore(subscribeTitle, () => document.title || DEFAULT_TITLE)
}

/** Set the browser tab title. */
export function applySiteTitle(title: string) {
  document.title = title || DEFAULT_TITLE
  titleListeners.forEach(listener => listener())
}

/** Point the favicon <link> at the given href, creating the tag if needed. */
export function applyFavicon(href: string) {
  let link = document.querySelector<HTMLLinkElement>('link[rel="icon"]')
  if (!link) {
    link = document.createElement('link')
    link.rel = 'icon'
    document.head.appendChild(link)
  }
  link.href = href
}

/** Fetch the configured branding theme (color + site title) and apply it. Falls back silently. */
export function loadBrandingTheme(): Promise<void> {
  return fetch('/branding/theme')
    .then(r => (r.ok ? r.json() : null))
    .then(data => {
      if (data?.colorPrimary) applyPrimary(data.colorPrimary)
      applySiteTitle(data?.siteTitle || DEFAULT_TITLE)
    })
    .catch(() => {})
}

/** Subscribe to the current primary color (re-renders on change). */
export function usePrimary(): string {
  const [c, setC] = useState(currentPrimary)
  useEffect(() => {
    listeners.add(setC)
    return () => {
      listeners.delete(setC)
    }
  }, [])
  return c
}
