// Usage statistics (schema 2), shared like ./consent. Nothing is listened to, counted, queued or
// stored before the matching choice: 'a' for visits and controls, 'i' for interaction zones.
// The browser sends keys written in the code only: never a text, a value, an address or an id.
// The server reads the choice itself and drops whatever was not accepted.
import { allowed, consent, onConsentChange, onWithdraw } from './consent'

export type UsageSurface = 'website' | 'blog' | 'docs' | 'dashboard' | 'portal' | 'forum'
export type AudienceEvent =
  | 'page_view' | 'control_activate' | 'plan_compare' | 'plan_select' | 'article_read' | 'article_cta'
  | 'checkout_step' | 'checkout_error' | 'migration_start' | 'migration_submit'
  | 'upgrade_offer_seen' | 'upgrade_offer_open' | 'upgrade_result'
  | 'search_open' | 'search_empty' | 'search_select'

export type UsageFields = Partial<Record<
  'route_key' | 'control_key' | 'placement' | 'plan_code' | 'article_key' | 'step' | 'outcome' | 'code' | 'bucket', string
>>

/** The data-kh-* values of a control. */
export type ControlUse = { khTrack?: string; khEvent?: string; khPlan?: string; khPeriod?: string }

export type UsageOptions = {
  surface: UsageSurface
  /** '' on kmerhosting.com, 'https://kmerhosting.com' elsewhere. */
  apiOrigin?: string
  locale: () => string
  /** Key of the screen ('service.detail'), or null for a screen that is not classified: nothing is measured there. */
  route: () => string | null
  /** Article shown ('da-a01', 'other'), if any. */
  article?: () => string | null
  /** True only on public reading pages. Leave it out in the apps: no zone is then ever measured. */
  interactions?: () => boolean
  /** Meaning of a link without data-kh-track, from its address (a closed table), or null: not counted. */
  link?: (link: HTMLAnchorElement) => ControlUse | null
  /** Version of the page layout ('v1' when left out), so that two designs are not mixed in the zone figures. */
  layout?: string
}

const AUDIENCE_EVENTS: readonly string[] = [
  'page_view', 'control_activate', 'plan_compare', 'plan_select', 'article_read', 'article_cta', 'checkout_step', 'checkout_error',
  'migration_start', 'migration_submit', 'upgrade_offer_seen', 'upgrade_offer_open', 'upgrade_result',
  'search_open', 'search_empty', 'search_select',
]
/** What the blog says with a `kh:search` event: its search, and how many results it showed. Never the words. */
const SEARCH_EVENTS: readonly string[] = ['search_open', 'search_empty', 'search_select']
const RESULTS: readonly string[] = ['1', '2to3', '4to10', 'gt10']
/** Events that keep the guide read just before, so that a sale can be credited to it. */
const CREDITED: readonly string[] = ['plan_select', 'migration_start', 'migration_submit', 'checkout_step']
/** Places the server knows. A control says its own (data-kh-placement) or takes the one named in its zone ('site.header'). */
const PLACEMENTS: readonly string[] = [
  'header', 'menu', 'hero', 'top', 'middle', 'end', 'sidebar', 'footer', 'card', 'table', 'tabs', 'list', 'form', 'dialog', 'banner', 'toolbar', 'inline',
]
const PERIODS: readonly string[] = ['1', '3', '6', '12']
const LEVELS = [25, 50, 75, 90]
const KEY = /^[a-z0-9]+([._-][a-z0-9]+)*$/
const IDLE = 30 * 60_000
const FLUSH_AFTER = 4000
const MAX_BATCH = 20
const MAX_BYTES = 8000

type Row = Record<string, string>
type Queued = { category: 'a' | 'i'; row: Row }
type Origin = { at: number; referrer: string; utm_source: string; utm_campaign: string; article: string }

let options: UsageOptions | null = null
let queue: Queued[] = []
let timer: ReturnType<typeof setTimeout> | undefined
let lastPage: string | null = null
let lastControl = { key: '', at: 0 }
let stopAudience: (() => void) | null = null
let stopZones: (() => void) | null = null

const key = (value: string | null | undefined, max = 80) => (value && value.length <= max && KEY.test(value) ? value : '')

// --- Session: random, per surface, in this tab only, renewed after 30 minutes without activity ---

const sessionName = () => `kh_session_${options?.surface}`
const ORIGIN = 'kh_origin'

function load<T extends { at: number }>(name: string): T | null {
  try {
    const saved = JSON.parse(sessionStorage.getItem(name) || 'null') as T | null
    return saved && Date.now() - saved.at < IDLE ? saved : null
  } catch {
    return null
  }
}

function store(name: string, value: object) {
  try { sessionStorage.setItem(name, JSON.stringify(value)) } catch { /* storage blocked */ }
}

let memory: { at: number; key: string } | null = null
function session(): string {
  let saved = load<{ at: number; key: string }>(sessionName()) ?? (memory && Date.now() - memory.at < IDLE ? memory : null)
  if (!saved || !/^[a-z0-9]{16,32}$/.test(saved.key)) {
    const bytes = crypto.getRandomValues(new Uint8Array(12))
    saved = { at: 0, key: Array.from(bytes, (byte) => byte.toString(16).padStart(2, '0')).join('') }
  }
  memory = { at: Date.now(), key: saved.key }
  store(sessionName(), memory)
  return saved.key
}

/** Where the visit comes from: the host of the referrer and two UTM values, never an address. */
function origin(): Origin {
  const query = new URLSearchParams(location.search)
  const utm = (name: string) => (query.get(`utm_${name}`) || '').trim().slice(0, 60)
  const saved = load<Origin>(ORIGIN)
  let next = saved
  if (!saved || (utm('source') && utm('source') !== saved.utm_source)) {
    let referrer = ''
    try { referrer = document.referrer ? new URL(document.referrer).host.slice(0, 100) : '' } catch { /* unreadable */ }
    next = { at: 0, referrer, utm_source: utm('source'), utm_campaign: utm('campaign'), article: saved?.article ?? '' }
  }
  next = { ...(next as Origin), at: Date.now() }
  if (arrival) {
    // What the browser says about the page before wins, unless it was one of ours or is not known.
    if (!next.utm_source && /^$|(^|\.)kmerhosting\.com$/.test(next.referrer)) next.referrer = arrival.host || next.referrer
    next.article = arrival.article || next.article
    arrival = null
  }
  store(ORIGIN, next)
  return next
}

// --- From one KmerHosting site to another ---
// The storage of a tab stops at the name of the site, so a visit that goes on to the dashboard or the
// portal would lose where it came from. With the 'a' choice only, a link to them says it with one word of
// this table, and the guide if one was followed: kh_from=google.da-b01. Nobody can be recognised with it.

const FROM = 'kh_from'
const FROM_TARGETS: readonly string[] = ['dash.kmerhosting.com', 'lxc.kmerhosting.com']
/** Each word and the host the server knows for it. Any other place is not passed on. */
const PLACES: readonly (readonly [string, string])[] = [
  ['gemini', 'gemini.google.com'], ['google', 'google.com'], ['google', 'com.google.android.googlequicksearchbox'], ['bing', 'bing.com'], ['duckduckgo', 'duckduckgo.com'], ['brave', 'search.brave.com'],
  ['yahoo', 'yahoo.com'], ['yandex', 'yandex.com'], ['baidu', 'baidu.com'], ['ecosia', 'ecosia.org'], ['chatgpt', 'chatgpt.com'], ['claude', 'claude.ai'],
  ['copilot', 'copilot.microsoft.com'], ['perplexity', 'perplexity.ai'], ['deepseek', 'deepseek.com'], ['meta', 'meta.ai'], ['grok', 'grok.com'],
  ['mistral', 'mistral.ai'], ['facebook', 'facebook.com'], ['instagram', 'instagram.com'], ['linkedin', 'linkedin.com'], ['linkedin', 'lnkd.in'], ['youtube', 'youtube.com'],
  ['x', 'x.com'], ['x', 't.co'], ['reddit', 'reddit.com'], ['whatsapp', 'whatsapp.com'], ['telegram', 'telegram.org'], ['github', 'github.com'], ['serlist', 'serlist.com'],
]
const ARTICLE = /^(da-[abc]0[1-7]|a-[0-9a-f]{8})$/
let arrival: { host: string; article: string } | null = null

function placeOf(from: Origin): string {
  const name = (from.utm_source || from.referrer).toLowerCase().replace(/^www\./, '').replace(/:\d+$/, '')
  if (/^(mail|accounts|aistudio|notebooklm)\./.test(name)) return ''
  // google.cm, yahoo.fr: the countries of the search engines.
  const engine = name.match(/^(?:[a-z]{2}\.)?(?:search\.)?(google|yahoo|yandex)\.[a-z]{2,3}(?:\.[a-z]{2})?$/)?.[1]
  return engine ?? PLACES.find(([word, host]) => name === word || name === host || name.endsWith(`.${host}`))?.[0] ?? ''
}

/** Adds the word to a link that is being followed, and takes it back: a copied address never has it. */
function passOn(link: HTMLAnchorElement) {
  const from = load<Origin>(ORIGIN)
  const before = link.getAttribute('href')
  if (!from || !before) return
  const place = placeOf(from)
  const article = ARTICLE.test(from.article) ? from.article : ''
  if (!place && !article) return
  try {
    const url = new URL(link.href)
    if (url.protocol !== 'https:' || !FROM_TARGETS.includes(url.hostname) || url.origin === location.origin || url.searchParams.has(FROM)) return
    const address = url.href.slice(0, url.href.length - url.hash.length)
    const after = `${address}${url.search ? '&' : '?'}${FROM}=${place || 'site'}${article && `.${article}`}${url.hash}`
    link.setAttribute('href', after)
    setTimeout(() => { if (link.getAttribute('href') === after) link.setAttribute('href', before) }, 0)
  } catch { /* not an address */ }
}

/** Reads the word once and removes it from the address, whatever the choice is. It stays in memory until the choice is known. */
function arrive() {
  const found = new URLSearchParams(location.search).get(FROM)
  if (found === null) return
  const [word, article = ''] = found.split('.')
  const host = PLACES.find(([name]) => name === word)?.[1] ?? ''
  const guide = ARTICLE.test(article) ? article : ''
  if (host || guide) arrival = { host, article: guide }
  // The other parameters keep their exact form: an order is read from them.
  const rest = location.search.slice(1).split('&').filter((part) => part.split('=')[0] !== FROM).join('&')
  try { history.replaceState(history.state, '', `${location.pathname}${rest && `?${rest}`}${location.hash}`) } catch { /* stays in the address */ }
}

// --- Queue ---

function push(category: 'a' | 'i', row: Row) {
  queue.push({ category, row })
  if (queue.length >= MAX_BATCH) flush()
  else timer ??= setTimeout(flush, FLUSH_AFTER)
}

function flush() {
  clearTimeout(timer)
  timer = undefined
  // The choice may have changed while they were waiting.
  const waiting = queue.filter((item) => allowed(item.category)).map((item) => item.row)
  queue = []
  while (waiting.length) {
    const events = waiting.splice(0, MAX_BATCH)
    let body = JSON.stringify({ schema_version: 2, events })
    while (body.length > MAX_BYTES && events.length > 1) {
      waiting.unshift(events.pop() as Row)
      body = JSON.stringify({ schema_version: 2, events })
    }
    const url = `${options?.apiOrigin ?? ''}/api/events`
    // Plain text: no extra request to ask for permission. Lost events are never sent again.
    try {
      void fetch(url, { method: 'POST', body, keepalive: true, credentials: 'include', headers: { 'content-type': 'text/plain' } }).catch(() => {})
    } catch { /* never disturbs the page */ }
  }
}

/** Counts one thing the visitor did. Does nothing without the 'a' choice or on an unclassified screen. */
export function track(event: AudienceEvent, fields: UsageFields = {}) {
  if (!options || !allowed('a') || !AUDIENCE_EVENTS.includes(event)) return
  const route = key(fields.route_key ?? options.route(), 60)
  if (!route) return
  const from = origin()
  const article = SEARCH_EVENTS.includes(event) ? '' : key(fields.article_key || options.article?.(), 20)
  if (event === 'article_cta' && article) store(ORIGIN, { ...from, article })
  const row: Row = { event, surface: options.surface, route_key: route, locale: options.locale(), session: session() }
  for (const name of ['control_key', 'placement', 'plan_code', 'step', 'outcome', 'code', 'bucket'] as const) {
    const value = key(fields[name])
    if (value) row[name] = value
  }
  const credited = article || (CREDITED.includes(event) ? from.article : '')
  if (credited) row.article_key = credited
  for (const name of ['referrer', 'utm_source', 'utm_campaign'] as const) if (from[name]) row[name] = from[name]
  push('a', row)
}

/**
 * One view of the current screen. Called by itself on page load and when the address changes; an
 * app whose router keeps the address may call it. The same screen twice in a row counts once.
 */
export function trackPage() {
  if (!options || !allowed('a')) return
  const shown = `${options.route()} ${location.pathname}`
  if (shown === lastPage) return
  if (document.visibilityState !== 'visible') return
  lastPage = shown
  track('page_view')
}

// --- Controls: data-kh-track="<key>" ---

const CONTROL = '[data-kh-track],[data-kh-notrack]'

function placementOf(control: HTMLElement): string {
  const own = control.closest<HTMLElement>('[data-kh-placement]')?.dataset.khPlacement
  if (own) return PLACEMENTS.includes(own) ? own : ''
  const zone = control.closest<HTMLElement>('[data-kh-zone]')?.dataset.khZone ?? ''
  return zone.split(/[._-]/).find((part) => PLACEMENTS.includes(part)) ?? ''
}

function onActivate(event: MouseEvent) {
  if (event.type === 'auxclick' && event.button !== 1) return
  if (event.detail > 1 || !(event.target instanceof Element)) return
  count(event.target)
  const link = event.target.closest<HTMLAnchorElement>('a[href]')
  if (link && !link.closest('[data-kh-notrack]')) passOn(link)
}

function count(target: Element) {
  const control = target.closest<HTMLElement>(options?.link ? `${CONTROL},a[href]` : CONTROL)
  if (!control || control.hasAttribute('data-kh-notrack') || control.closest('[data-kh-notrack]')) return
  const use: ControlUse | null | undefined = control.dataset.khTrack ? control.dataset : options?.link?.(control as HTMLAnchorElement)
  const name = key(use?.khTrack)
  if (!use || !name) return
  const now = Date.now()
  if (lastControl.key === name && now - lastControl.at < 500) return
  lastControl = { key: name, at: now }
  // data-kh-event gives a control its own event (plan_select...), instead of control_activate.
  const own = use.khEvent as AudienceEvent | undefined
  track(own && AUDIENCE_EVENTS.includes(own) ? own : 'control_activate', {
    // Only these two name their control; for the others the event says enough.
    control_key: !own || own === 'article_cta' ? name : '',
    placement: placementOf(control),
    plan_code: use.khPlan,
    article_key: control.closest<HTMLElement>('[data-kh-article]')?.dataset.khArticle,
    bucket: PERIODS.includes(use.khPeriod ?? '') ? `m${use.khPeriod}` : '',
  })
}

/** The search of the blog, said by the page itself: new CustomEvent('kh:search', { detail: { event, bucket } }). */
function onSearch(event: Event) {
  const said = (event as CustomEvent<{ event?: unknown; bucket?: unknown } | null>).detail
  const name = String(said?.event ?? '')
  const shown = String(said?.bucket ?? '')
  if (options?.surface !== 'blog' || !SEARCH_EVENTS.includes(name) || (name === 'search_select' && !RESULTS.includes(shown))) return
  track(name as AudienceEvent, name === 'search_select' ? { bucket: shown } : {})
}

/**
 * How far an article is read: 25, 50, 75 and 90 % of the element marked data-kh-read, each once per
 * page, and only after a few seconds on the page. The article key is on data-kh-article around it.
 */
function startReading() {
  let page = location.pathname
  let since = Date.now()
  let told = 0
  const look = () => {
    if (location.pathname !== page) { page = location.pathname; since = Date.now(); told = 0 }
    if (told >= 90 || document.visibilityState !== 'visible' || Date.now() - since < 5000) return
    const text = document.querySelector<HTMLElement>('[data-kh-read]')
    const article = text?.closest<HTMLElement>('[data-kh-article]')?.dataset.khArticle
    if (!text || !article) return
    const box = text.getBoundingClientRect()
    const read = box.height > 0 ? ((innerHeight - box.top) / box.height) * 100 : 0
    for (const level of LEVELS) {
      if (read < level || told >= level) continue
      told = level
      track('article_read', { article_key: article, bucket: String(level) })
    }
  }
  const timer = setInterval(look, 1000)
  return () => clearInterval(timer)
}

function startAudience() {
  let pending: ReturnType<typeof setTimeout> | undefined
  const moved = () => {
    clearTimeout(pending)
    // After the router has drawn the new screen.
    pending = setTimeout(trackPage, 300)
  }
  // Page changes without a reload, without replacing the functions of the page.
  let address = location.pathname
  const watch = setInterval(() => {
    if (location.pathname !== address) { address = location.pathname; moved() }
  }, 500)
  document.addEventListener('click', onActivate, { capture: true, passive: true })
  document.addEventListener('auxclick', onActivate, { capture: true, passive: true })
  document.addEventListener('visibilitychange', trackPage)
  document.addEventListener('kh:search', onSearch)
  trackPage()
  const stopReading = startReading()
  return () => {
    stopReading()
    clearTimeout(pending)
    clearInterval(watch)
    document.removeEventListener('click', onActivate, { capture: true })
    document.removeEventListener('auxclick', onActivate, { capture: true })
    document.removeEventListener('visibilitychange', trackPage)
    document.removeEventListener('kh:search', onSearch)
  }
}

// --- Interaction zones: summed in the page, sent once as durations per zone ---

const COLUMNS = 8
const ROWS = 6
const PRIVATE = 'form,input,textarea,select,[contenteditable],[role="dialog"],dialog,iframe,canvas,[data-kh-notrack],#kh-consent'

const bucket = (time: number) => (time < 1000 ? 'lt1s' : time < 5000 ? '1to5s' : time < 15_000 ? '5to15s' : 'gt15s')

function startZones() {
  let page = ''
  let zones = new Map<string, number>()
  let cells = new Map<string, number>()
  let reached = 0
  let told = 0
  let last = 0
  let route = ''

  const open = () => {
    page = location.pathname
    route = options?.interactions?.() ? key(options.route(), 60) : ''
    zones = new Map()
    cells = new Map()
    reached = 0
    told = 0
    last = 0
  }
  const common = (): Row => ({
    event: 'interaction_summary', surface: (options as UsageOptions).surface, route_key: route,
    locale: (options as UsageOptions).locale(), layout: options?.layout ?? 'v1',
  })
  // Each level once per page, sent when the page is left or hidden (phones may never come back).
  const sendDepth = () => {
    if (!route) return
    for (const level of LEVELS) if (reached >= level && told < level) push('i', { ...common(), zone: 'scroll', bucket: String(level) })
    told = Math.max(told, reached)
  }
  const close = () => {
    sendDepth()
    if (route) {
      // The places that counted most; a short pass over everything else says nothing.
      const top = (map: Map<string, number>, max: number) => [...map].sort((x, y) => y[1] - x[1]).slice(0, max)
      for (const [zone, time] of [...top(zones, 12), ...top(cells, 12)]) push('i', { ...common(), zone, bucket: bucket(time) })
    }
    open()
  }
  // Four looks a second at most, only while the mouse moves over a visible page.
  const onMove = (event: PointerEvent) => {
    if (!route || !allowed('i') || event.pointerType !== 'mouse' || document.visibilityState !== 'visible') return
    const now = Date.now()
    const spent = now - last
    if (spent < 250) return
    last = now
    const target = event.target instanceof Element ? event.target : null
    if (!target || target.closest(PRIVATE)) return
    // A pause longer than two seconds is an absence.
    const time = spent > 2000 ? 250 : spent
    const zone = key(target.closest<HTMLElement>('[data-kh-zone]')?.dataset.khZone, 60)
    if (zone) zones.set(zone, (zones.get(zone) ?? 0) + time)
    const column = Math.min(COLUMNS - 1, Math.floor((event.clientX / innerWidth) * COLUMNS))
    const row = Math.min(ROWS - 1, Math.floor((event.clientY / innerHeight) * ROWS))
    const cell = `grid.c${column}r${row}`
    cells.set(cell, (cells.get(cell) ?? 0) + time)
  }
  let scrollTimer: ReturnType<typeof setTimeout> | undefined
  const onScroll = () => {
    scrollTimer ??= setTimeout(() => {
      scrollTimer = undefined
      const height = document.documentElement.scrollHeight
      // A page that fits on the screen has no reading depth.
      if (!route || !allowed('i') || height <= innerHeight * 1.2) return
      reached = Math.max(reached, ((scrollY + innerHeight) / height) * 100)
    }, 250)
  }
  const watch = setInterval(() => { if (location.pathname !== page) close() }, 500)
  const onHide = () => { if (document.visibilityState === 'hidden') { sendDepth(); flush() } }
  const onLeave = () => { close(); flush() }
  open()
  document.addEventListener('pointermove', onMove, { passive: true })
  document.addEventListener('scroll', onScroll, { passive: true })
  document.addEventListener('visibilitychange', onHide)
  window.addEventListener('pagehide', onLeave)
  return () => {
    clearInterval(watch)
    clearTimeout(scrollTimer)
    document.removeEventListener('pointermove', onMove)
    document.removeEventListener('scroll', onScroll)
    document.removeEventListener('visibilitychange', onHide)
    window.removeEventListener('pagehide', onLeave)
  }
}

/** Removes what the statistics kept in this tab, including the record of the previous version. */
function forget() {
  memory = null
  arrival = null
  try {
    for (const name of Object.keys(sessionStorage)) {
      if (name.startsWith('kh_session_') || name === ORIGIN || name === 'kh_visit') sessionStorage.removeItem(name)
    }
  } catch { /* storage blocked */ }
}

function update() {
  if (allowed('a')) stopAudience ??= startAudience()
  else {
    stopAudience?.()
    stopAudience = null
    if (consent().known) forget()
  }
  if (allowed('i') && options?.interactions) stopZones ??= startZones()
  else if (stopZones) { stopZones(); stopZones = null }
}

/** Call once, before or after installConsent(). */
export function installUsage(given: UsageOptions) {
  if (options) return
  options = given
  arrive()
  onWithdraw('a', () => {
    stopAudience?.()
    stopAudience = null
    queue = queue.filter((item) => item.category !== 'a')
    lastPage = null
    forget()
  })
  onWithdraw('i', () => {
    stopZones?.()
    stopZones = null
    queue = queue.filter((item) => item.category !== 'i')
  })
  onConsentChange(update)
  update()
  window.addEventListener('pagehide', flush)
  document.addEventListener('visibilitychange', () => { if (document.visibilityState === 'hidden') flush() })
}
