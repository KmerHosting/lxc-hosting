// Privacy choices of a visitor, shared by the website, /visits.js (blog and documentation), the
// dashboard, the VPS portal and the forum. Keep the copies identical; no import, no framework.
//
// The choice lives in a signed cookie of kmerhosting.com that scripts cannot read. It is asked
// once per page load (GET /api/consent). Whatever goes wrong, everything optional stays off, and
// nothing that happened before an answer is kept for later.

/** a: audience measurement, i: interactions, c: live chat, m: affiliation. */
export const CONSENT_CATEGORIES = ['a', 'i', 'c', 'm'] as const
export type ConsentCategory = (typeof CONSENT_CATEGORIES)[number]

export type Consent = {
  /** The API answered. When false, show no card: a choice could not be saved either. */
  known: boolean
  /** A valid choice exists (an empty list is a refusal). */
  decided: boolean
  categories: readonly ConsentCategory[]
  /** End of the choice, in milliseconds, or null. */
  expires: number | null
}

const NOTHING: Consent = { known: false, decided: false, categories: [], expires: null }
const TIMEOUT = 5000

let api = ''
let current: Consent = NOTHING
/** True while a page restored from the back/forward cache waits for a fresh answer. */
let paused = false
let reading: Promise<Consent> | null = null
let version = 0
let channel: BroadcastChannel | null = null
let installed = false
/** Withdrawn here, but the server could not save it yet: stays off whatever the cookie says. */
let unsaved: readonly ConsentCategory[] = []
const listeners = new Set<(next: Consent, previous: Consent) => void>()
const withdrawals = new Map<ConsentCategory, Set<() => void>>()

function isCategory(value: unknown): value is ConsentCategory {
  return (CONSENT_CATEGORIES as readonly unknown[]).includes(value)
}

/** Global Privacy Control: affiliation is never on, and never preselected. */
export function privacySignal(): boolean {
  return typeof navigator !== 'undefined' && (navigator as Navigator & { globalPrivacyControl?: boolean }).globalPrivacyControl === true
}

function clean(list: unknown): ConsentCategory[] {
  const sent = Array.isArray(list) ? list : []
  return CONSENT_CATEGORIES.filter((category) => sent.includes(category) && !(category === 'm' && privacySignal()))
}

function parse(body: unknown): Consent {
  const answer = (body ?? {}) as { decided?: unknown; categories?: unknown; expires?: unknown }
  if (typeof answer.decided !== 'boolean') return NOTHING
  if (!answer.decided) return { ...NOTHING, known: true }
  const expires = typeof answer.expires === 'string' ? Date.parse(answer.expires) : Number.NaN
  if (!(expires > Date.now())) return { ...NOTHING, known: true }
  return { known: true, decided: true, categories: clean(answer.categories), expires }
}

function expired() {
  return current.expires !== null && current.expires <= Date.now()
}

/** The choice as it is known now; everything is off until the API has answered. */
export function consent(): Consent {
  return expired() ? { ...NOTHING, known: current.known } : current
}

/** Is this use allowed right now? Ask again each time something is about to be done. */
export function allowed(category: ConsentCategory): boolean {
  return !paused && consent().categories.includes(category)
}

function apply(next: Consent) {
  const previous = current
  current = next
  for (const category of CONSENT_CATEGORIES) {
    if (previous.categories.includes(category) && !next.categories.includes(category)) {
      for (const stop of [...(withdrawals.get(category) ?? [])]) {
        try { stop() } catch { /* the other uses must stop too */ }
      }
    }
  }
  for (const listener of [...listeners]) {
    try { listener(next, previous) } catch { /* one listener never blocks the others */ }
  }
}

async function request(init: RequestInit): Promise<Consent> {
  const stop = new AbortController()
  const timer = setTimeout(() => stop.abort(), TIMEOUT)
  try {
    const answer = await fetch(`${api}/api/consent`, { credentials: 'include', cache: 'no-store', signal: stop.signal, ...init })
    if (!answer.ok) return NOTHING
    return parse(await answer.json())
  } catch {
    return NOTHING
  } finally {
    clearTimeout(timer)
  }
}

/** Reads the choice again. Calls made at the same time share one request. */
export function readConsent(): Promise<Consent> {
  if (reading) return reading
  const asked = ++version
  const answer = (async () => {
    let next = await request({})
    // One short cut of the network is not a withdrawal: ask a second time before stopping.
    if (!next.known) {
      await new Promise((resolve) => setTimeout(resolve, 1500))
      if (asked === version) next = await request({})
    }
    // A choice made while the request was travelling is newer than its answer.
    if (asked === version) {
      reading = null
      paused = false
      apply({ ...next, categories: next.categories.filter((category) => !unsaved.includes(category)) })
    }
    return current
  })()
  reading = answer
  return answer
}

/**
 * Saves a choice. What is no longer wanted stops at once, before the server answers; what is newly
 * wanted starts only when the server has saved it. Resolves to false when it could not be saved.
 */
export async function saveConsent(categories: readonly ConsentCategory[]): Promise<boolean> {
  const wanted = clean(categories)
  const asked = ++version
  reading = null
  const kept = current.categories.filter((category) => wanted.includes(category))
  unsaved = CONSENT_CATEGORIES.filter((category) => !wanted.includes(category))
  if (kept.length !== current.categories.length) apply({ ...current, categories: kept })
  const saved = await request({
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ categories: wanted }),
  })
  if (asked !== version) return saved.decided
  paused = false
  if (!saved.decided) return false
  unsaved = []
  apply(saved)
  channel?.postMessage({ categories: saved.categories })
  return true
}

/** Called after every change of the choice, and once the first answer is there. */
export function onConsentChange(listener: (next: Consent, previous: Consent) => void): () => void {
  listeners.add(listener)
  return () => listeners.delete(listener)
}

/** What to stop, empty and delete when a category is withdrawn or expires. */
export function onWithdraw(category: ConsentCategory, stop: () => void): () => void {
  const set = withdrawals.get(category) ?? new Set()
  withdrawals.set(category, set.add(stop))
  return () => set.delete(stop)
}

/**
 * Starts the client. `apiOrigin` is '' on kmerhosting.com and 'https://kmerhosting.com' on the
 * dashboard, the portal and the forum.
 */
export function installConsent(apiOrigin = ''): Promise<Consent> {
  if (installed) return reading ?? Promise.resolve(current)
  installed = true
  api = apiOrigin.replace(/\/$/, '')
  try {
    channel = new BroadcastChannel('kh-consent')
    channel.onmessage = (event) => {
      // Another tab changed the choice: drop what it withdrew now, then read the real value.
      const wanted = clean((event.data as { categories?: unknown } | null)?.categories)
      const kept = current.categories.filter((category) => wanted.includes(category))
      if (kept.length !== current.categories.length) apply({ ...current, categories: kept })
      version++
      reading = null
      void readConsent()
    }
  } catch { /* old browser: the other tabs read the choice when they are shown again */ }
  window.addEventListener('pageshow', (event) => {
    if (!event.persisted) return
    paused = true
    version++
    reading = null
    void readConsent()
  })
  document.addEventListener('visibilitychange', () => {
    if (document.visibilityState === 'visible') void readConsent()
  })
  // An open page does not outlive its choice.
  setInterval(() => { if (expired()) apply({ ...NOTHING, known: true }) }, 60_000)
  return readConsent()
}
