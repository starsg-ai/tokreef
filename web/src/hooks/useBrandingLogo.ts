import { useState, useEffect } from 'react'

const defaultLogo = '/favicon.png'

// Module-level cache: single HEAD check shared across all components
let resolved: string | undefined
let promise: Promise<string> | undefined

function doCheck(): Promise<string> {
  if (!promise) {
    promise = fetch('/branding/logo', { method: 'HEAD' })
      .then(r => {
        resolved = r.ok ? `/branding/logo?v=${Date.now()}` : defaultLogo
        return resolved
      })
      .catch(() => {
        resolved = defaultLogo
        return defaultLogo
      })
  }
  return promise
}

/** Resolve the branding logo (custom or default) so the first render has it — no flash. */
export function loadBrandingLogo(): Promise<void> {
  return doCheck().then(() => {})
}

export function useBrandingLogo(): string {
  const [logo, setLogo] = useState(resolved || defaultLogo)

  useEffect(() => {
    if (resolved) {
      setLogo(resolved)
      return
    }
    doCheck().then(setLogo)
  }, [])

  return logo
}

/** Call after uploading or deleting a logo to re-check */
export function invalidateBrandingLogo() {
  resolved = undefined
  promise = undefined
}

export { defaultLogo }
