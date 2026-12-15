// Promotional banner at the top of the page. The campaign (label, message, percentage, dates,
// button) comes from the admin console through the dashboard-site-campaigns function, so a new
// offer needs no code change. Same component in the website and the LXC platform.
// One slim line; the text scrolls only when it does not fit.
import { dash } from "@/lib/app-urls";
import { Show, createEffect, createSignal, onCleanup, onMount } from 'solid-js'
import { Button } from '@/components/ui/carbon'
import Checkmark16 from '@carbon/icons/es/checkmark/16'
import ChevronRight16 from '@carbon/icons/es/chevron--right/16'
import Close16 from '@carbon/icons/es/close/16'
import Copy16 from '@carbon/icons/es/copy/16'

type Surface = 'dash' | 'website' | 'lxc'

export type SiteCampaign = {
  id: string
  label: string
  purpose: 'topup_bonus' | 'promo_code' | 'announcement'
  percent: number | null
  minTopupMicros: number | null
  promoCode: string | null
  message: { en: string; fr: string }
  actionLabel: { en: string | null; fr: string | null }
  actionUrl: string | null
  startsAt: string
  endsAt: string
}

const CAMPAIGNS_URL = 'https://igihzeyfgwhnuiflamvn.supabase.co/functions/v1/dashboard-site-campaigns'
const DASH_URL = dash("/")
const HIDDEN_KEY = (id: string) => `kh-campaign-hidden:${id}`

const ui = {
  en: { action: 'Get the offer', copy: 'Copy code', copied: 'Copied', copyLabel: (code: string) => `Copy the code ${code}`, close: (label: string) => `Hide the ${label} banner` },
  fr: { action: 'Profiter de l’offre', copy: 'Copier le code', copied: 'Copié', copyLabel: (code: string) => `Copier le code ${code}`, close: (label: string) => `Masquer la bannière ${label}` },
}

/** "1er décembre", "15 janvier": the short French month ends with a dot ("déc."), which doubled the
 *  full stop at the end of a message. */
function frenchDate(value: Date) {
  const day = Number(value.toLocaleDateString('fr-FR', { day: 'numeric', timeZone: 'Africa/Douala' }))
  const month = value.toLocaleDateString('fr-FR', { month: 'long', timeZone: 'Africa/Douala' })
  return `${day === 1 ? '1er' : day} ${month}`
}

/** Fills {percent}, {min}, {code} and {end} so the text follows the campaign settings. */
export function campaignText(campaign: SiteCampaign, french: boolean) {
  const minimum = campaign.minTopupMicros ? Number((campaign.minTopupMicros / 1_000_000).toFixed(2)) : 0
  // The end date is exclusive (00:00 the next day), so show the last full day.
  const lastDay = new Date(Date.parse(campaign.endsAt) - 1000)
  const end = french ? frenchDate(lastDay) : lastDay.toLocaleDateString('en-US', { month: 'short', day: 'numeric', timeZone: 'Africa/Douala' })
  // Function replacers, so a "$" in a value is never read as a replacement pattern.
  return (french ? campaign.message.fr : campaign.message.en)
    .replaceAll('{percent}', () => String(campaign.percent ?? ''))
    .replaceAll('{min}', () => (minimum ? (french ? `${minimum} $` : `$${minimum}`) : ''))
    .replaceAll('{code}', () => campaign.promoCode || '')
    .replaceAll('{end}', () => end)
}

/** Where the button goes when the campaign has no link of its own. */
function defaultLink(campaign: SiteCampaign, surface: Surface) {
  if (campaign.actionUrl) return campaign.actionUrl
  if (campaign.purpose === 'topup_bonus') {
    const minimum = campaign.minTopupMicros ? Math.ceil(campaign.minTopupMicros / 1_000_000) : 25
    return `${DASH_URL}?view=credit&checkout_amount=${minimum}`
  }
  // A promo code is typed at checkout. The website sends people to the dashboard to order; the
  // dashboard and the LXC platform have their own order pages, so there the banner only offers
  // to copy the code.
  if (campaign.purpose === 'promo_code') return surface === 'website' ? DASH_URL : null
  return null
}

// One request per page load for every component that needs the running campaigns.
const campaignRequests = new Map<Surface, Promise<SiteCampaign[]>>()
export function loadCampaigns(surface: Surface) {
  let request = campaignRequests.get(surface)
  if (!request) {
    request = fetch(`${CAMPAIGNS_URL}?surface=${surface}`)
      .then((response) => (response.ok ? response.json() : { campaigns: [] }))
      .then((payload: { campaigns?: SiteCampaign[] }) => (payload.campaigns || []).filter((item) => Date.parse(item.endsAt) > Date.now()))
      .catch(() => [])
    campaignRequests.set(surface, request)
  }
  return request
}

/** The running top-up bonus campaign, if any (even when its banner was hidden). */
export function topupBonusCampaign(surface: Surface) {
  const [campaign, setCampaign] = createSignal<SiteCampaign | null>(null)
  void loadCampaigns(surface).then((items) => setCampaign(items.find((item) => item.purpose === 'topup_bonus' && item.percent) || null))
  return campaign
}

export function PromoBanner(props: { locale: string; surface: Surface; onTopUp?: () => void }) {
  const [campaign, setCampaign] = createSignal<SiteCampaign | null>(null)
  const [scrolling, setScrolling] = createSignal(false)
  const [copied, setCopied] = createSignal(false)
  let ref: HTMLDivElement | undefined
  let viewportRef: HTMLDivElement | undefined
  let textRef: HTMLSpanElement | undefined
  const french = () => String(props.locale || '').startsWith('fr')
  const copy = () => (french() ? ui.fr : ui.en)

  onMount(() => {
    let cancelled = false
    void loadCampaigns(props.surface).then((campaigns) => {
      if (cancelled) return
      const next = campaigns.find((item) => {
        try { return localStorage.getItem(HIDDEN_KEY(item.id)) !== 'hidden' } catch { return true }
      })
      setCampaign(next || null)
    })
    onCleanup(() => { cancelled = true })
  })

  // Publishes the banner height (--kh-promo-offset) so the fixed header moves down under it.
  createEffect(() => {
    const root = document.documentElement
    const current = campaign()
    const node = ref
    if (!current || !node) {
      root.style.removeProperty('--kh-promo-offset')
      return
    }
    const update = () => {
      root.style.setProperty('--kh-promo-offset', `${node.offsetHeight}px`)
      if (viewportRef && textRef) setScrolling(textRef.scrollWidth > viewportRef.clientWidth + 1)
    }
    const observer = new ResizeObserver(update)
    observer.observe(node)
    onCleanup(() => {
      observer.disconnect()
      root.style.removeProperty('--kh-promo-offset')
    })
  })

  const hide = () => {
    const current = campaign()
    if (!current) return
    try { localStorage.setItem(HIDDEN_KEY(current.id), 'hidden') } catch { /* storage blocked */ }
    setCampaign(null)
  }
  const code = () => {
    const current = campaign()
    return current?.purpose === 'promo_code' ? current.promoCode : null
  }
  const copyCode = async () => {
    const value = code()
    if (!value) return
    try {
      await navigator.clipboard.writeText(value)
      setCopied(true)
      window.setTimeout(() => setCopied(false), 2000)
    } catch { /* Clipboard refused: the code stays readable in the text. */ }
  }

  return (
    <Show when={campaign()}>
      {(current) => {
        const label = () => <><strong>{current().label}</strong>: {campaignText(current(), french())}</>
        const actionLabel = () => (french() ? current().actionLabel.fr : current().actionLabel.en) || copy().action
        const topUpHere = () => current().purpose === 'topup_bonus' && !current().actionUrl && props.onTopUp
        const link = () => defaultLink(current(), props.surface)
        return (
          <div ref={ref} class="promo-banner" role="region" aria-label={current().label}>
            <div ref={viewportRef} class={scrolling() ? 'promo-banner__viewport is-scrolling' : 'promo-banner__viewport'}>
              <div class="promo-banner__track">
                <span ref={textRef} class="promo-banner__text">{label()}</span>
                <Show when={scrolling()}><span class="promo-banner__text" aria-hidden="true">{label()}</span></Show>
              </div>
            </div>
            <Show when={code()}>
              {(value) => (
                <Button size="sm" kind="ghost" class="promo-banner__action" icon={copied() ? Checkmark16 : Copy16} aria-label={copy().copyLabel(value())} onClick={() => void copyCode()}>
                  {copied() ? copy().copied : copy().copy}
                </Button>
              )}
            </Show>
            <Show when={topUpHere()} fallback={
              <Show when={link()}>
                {(href) => <Button size="sm" kind="ghost" class="promo-banner__action" href={href()} icon={ChevronRight16}>{actionLabel()}</Button>}
              </Show>
            }>
              <Button size="sm" kind="ghost" class="promo-banner__action" icon={ChevronRight16} onClick={() => props.onTopUp?.()}>{actionLabel()}</Button>
            </Show>
            <span class="promo-banner__close">
              <Button size="sm" kind="ghost" iconOnly bareIcon align="bottom-end" label={copy().close(current().label)} icon={Close16} onClick={hide} />
            </span>
          </div>
        )
      }}
    </Show>
  )
}
