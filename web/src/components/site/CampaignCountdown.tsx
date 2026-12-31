// Countdown of the promotional banner: "07:52:23 remaining" during the last 24 hours of an offer.
// The same file is in the website, the dashboard and the VPS portal.
import { Show, createEffect, createSignal, onCleanup, onMount } from 'solid-js'
import { countdownTime, remainingWords, type CampaignTexts } from '@/lib/campaign-text'

export function CampaignCountdown(props: { campaign: CampaignTexts; locale: string; onEnd: () => void }) {
  const [now, setNow] = createSignal(Date.now())
  const left = () => Date.parse(props.campaign.endsAt) - now()
  const words = () => remainingWords(props.campaign, props.locale)
  onMount(() => {
    const timer = window.setInterval(() => setNow(Date.now()), 1000)
    onCleanup(() => window.clearInterval(timer))
  })
  // The offer is over: the banner goes away by itself.
  createEffect(() => {
    if (left() <= 0) props.onEnd()
  })
  return (
    <Show when={countdownTime(left())}>
      {(time) => (
        <span class="promo-banner__countdown" role="timer" aria-live="off">
          <Show when={words().before}><span class="promo-banner__countdown-word">{words().before}</span></Show>
          <span dir="ltr">{time()}</span>
          <Show when={words().after}><span class="promo-banner__countdown-word">{words().after}</span></Show>
        </span>
      )}
    </Show>
  )
}
