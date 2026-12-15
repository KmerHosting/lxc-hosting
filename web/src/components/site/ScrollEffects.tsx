import { createEffect, on, onCleanup, onMount } from 'solid-js'
import { useLocation } from '@solidjs/router'

// Site-wide scroll behaviour, inspired by the Runverse landing page:
// - the header turns translucent once the page scrolls, hides while scrolling down
//   and comes back as soon as the visitor scrolls up;
// - a thin progress line under the header follows the reading position;
// - sections and cards below the fold fade and rise in when they reach the viewport.
// Nothing is hidden before JavaScript runs, and reduced-motion visitors get no motion.

const REVEAL_SELECTOR = [
  'main .kh-band .cds--css-grid > *',
  'main .stack-rails',
  'main [data-reveal]',
].join(', ')

const STAGGER_SELECTOR = '.kh-tile-grid > *'

export function ScrollEffects() {
  const location = useLocation()

  onMount(() => {
    const root = document.documentElement
    let lastY = window.scrollY
    let frame = 0

    const update = () => {
      frame = 0
      const y = window.scrollY
      const max = root.scrollHeight - window.innerHeight
      root.style.setProperty('--kh-scroll-progress', String(max > 0 ? Math.min(1, y / max) : 0))
      root.classList.toggle('kh-scrolled', y > 8)
      // Footer arrival: 0 when the footer top meets the bottom of the screen, 1 once it is fully in view.
      const footer = document.querySelector('.kh-footer')
      if (footer) {
        const rect = footer.getBoundingClientRect()
        const reveal = Math.min(1, Math.max(0, (window.innerHeight - rect.top) / Math.min(rect.height, window.innerHeight)))
        root.style.setProperty('--kh-footer-progress', reveal.toFixed(3))
      }
      if (Math.abs(y - lastY) > 6) {
        const menuOpen = Boolean(document.querySelector('.kh-header [aria-expanded="true"]'))
        root.classList.toggle('kh-nav-hidden', y > lastY && y > 160 && !menuOpen)
        lastY = y
      }
    }

    const onScroll = () => {
      if (!frame) frame = window.requestAnimationFrame(update)
    }

    update()
    window.addEventListener('scroll', onScroll, { passive: true })
    window.addEventListener('resize', onScroll)
    onCleanup(() => {
      window.removeEventListener('scroll', onScroll)
      window.removeEventListener('resize', onScroll)
      if (frame) window.cancelAnimationFrame(frame)
      root.classList.remove('kh-nav-hidden')
    })
  })

  // Smooth wheel scrolling, the same technique as runverse.kmerhosting.com: mouse-wheel
  // steps move a target position and the page glides a fraction of the way there each
  // frame, so even fast scrolling feels soft and eases into the top and the footer.
  // Only for a mouse (fine pointer) without reduced motion; touch, trackpad momentum on
  // touch devices, keyboard and scrollable inner areas keep native behaviour.
  onMount(() => {
    const root = document.documentElement
    if (window.matchMedia('(prefers-reduced-motion: reduce)').matches) return
    if (!window.matchMedia('(pointer: fine)').matches) return

    const state = { current: window.scrollY, target: window.scrollY, running: false }
    const maxScroll = () => root.scrollHeight - window.innerHeight
    const clamp = (value: number) => Math.min(maxScroll(), Math.max(0, value))

    const canScrollInside = (element: Element | null, delta: number) => {
      let node = element
      while (node && node !== document.body && node !== root) {
        const style = getComputedStyle(node)
        if ((style.overflowY === 'auto' || style.overflowY === 'scroll') && node.scrollHeight > node.clientHeight) {
          if (delta > 0 && node.scrollTop + node.clientHeight < node.scrollHeight - 1) return true
          if (delta < 0 && node.scrollTop > 0) return true
        }
        node = node.parentElement
      }
      return false
    }

    const step = () => {
      if (!state.running) return
      state.current += (state.target - state.current) * 0.11
      if (Math.abs(state.target - state.current) < 0.4) {
        state.current = state.target
        state.running = false
      }
      window.scrollTo(0, state.current)
      if (state.running) window.requestAnimationFrame(step)
    }

    const onWheel = (event: WheelEvent) => {
      if (event.ctrlKey || Math.abs(event.deltaX) > Math.abs(event.deltaY)) return
      if (document.querySelector('.cds--modal.is-visible, .cds--side-nav--expanded')) return
      const delta = event.deltaY * (event.deltaMode === 1 ? 40 : event.deltaMode === 2 ? window.innerHeight : 1)
      if (canScrollInside(event.target as Element, delta)) return
      event.preventDefault()
      state.target = clamp((state.running ? state.target : window.scrollY) + delta)
      if (!state.running) {
        state.running = true
        state.current = window.scrollY
        window.requestAnimationFrame(step)
      }
    }

    const onScroll = () => {
      if (!state.running) state.current = state.target = window.scrollY
    }

    root.classList.add('kh-lerp')
    window.addEventListener('wheel', onWheel, { passive: false })
    window.addEventListener('scroll', onScroll, { passive: true })
    onCleanup(() => {
      root.classList.remove('kh-lerp')
      window.removeEventListener('wheel', onWheel)
      window.removeEventListener('scroll', onScroll)
      state.running = false
    })
  })

  createEffect(on(() => location.pathname, () => {
    if (window.matchMedia('(prefers-reduced-motion: reduce)').matches) return
    if (!('IntersectionObserver' in window)) return

    const observer = new IntersectionObserver((entries) => {
      for (const entry of entries) {
        if (!entry.isIntersecting) continue
        entry.target.classList.add('kh-revealed')
        observer.unobserve(entry.target)
      }
    }, { rootMargin: '0px 0px -8% 0px', threshold: 0.08 })

    const mark = (element: Element, delay: number) => {
      if (!(element instanceof HTMLElement) || element.dataset.khReveal) return
      element.dataset.khReveal = 'true'
      // Content already on screen stays put: only what is still below the fold animates in.
      if (element.getBoundingClientRect().top < window.innerHeight * 0.92) return
      element.style.setProperty('--kh-reveal-delay', `${delay}ms`)
      element.classList.add('kh-reveal')
      observer.observe(element)
    }

    const scan = () => {
      document.querySelectorAll(REVEAL_SELECTOR).forEach((element) => mark(element, 0))
      document.querySelectorAll(STAGGER_SELECTOR).forEach((element) => {
        const index = element.parentElement ? Array.prototype.indexOf.call(element.parentElement.children, element) : 0
        mark(element, Math.min(index, 8) * 70)
      })
    }

    const timer = window.setTimeout(scan, 60)
    onCleanup(() => {
      window.clearTimeout(timer)
      observer.disconnect()
    })
  }))

  return <div class="kh-scroll-progress" aria-hidden="true" />
}
