// Animated thumb under the selected button of every Carbon ContentSwitcher on the page
// (smooth-ui.scss draws it from --kh-thumb-x and --kh-thumb-w). Same code as the source.
import { onCleanup, onMount } from 'solid-js'

const READY = 'kh-switch-ready'
const INSTANT = 'kh-switch-instant'

function place(switcher: HTMLElement) {
  const selected = switcher.querySelector<HTMLElement>(':scope > .cds--content-switcher-btn.cds--content-switcher--selected')
  if (!selected || !selected.offsetWidth) {
    switcher.classList.remove(READY)
    return
  }
  switcher.style.setProperty('--kh-thumb-x', `${selected.offsetLeft}px`)
  switcher.style.setProperty('--kh-thumb-w', `${selected.offsetWidth}px`)
  if (!switcher.classList.contains(READY)) {
    // First placement: appear under the selected option, without sliding in from the edge.
    switcher.classList.add(INSTANT, READY)
    requestAnimationFrame(() => requestAnimationFrame(() => switcher.classList.remove(INSTANT)))
  }
}

function install() {
  const watched = new WeakSet<Element>()
  let frame = 0
  const resize = new ResizeObserver((entries) => {
    for (const entry of entries) {
      const target = entry.target as HTMLElement
      const switcher = target.classList.contains('cds--content-switcher') ? target : target.parentElement
      if (switcher) place(switcher)
    }
  })
  const scan = () => {
    frame = 0
    document.querySelectorAll<HTMLElement>('.cds--content-switcher:not(.cds--content-switcher--icon-only)').forEach((switcher) => {
      for (const node of [switcher, ...Array.from(switcher.children)]) {
        if (!watched.has(node)) {
          watched.add(node)
          resize.observe(node)
        }
      }
      place(switcher)
    })
  }
  const schedule = () => { if (!frame) frame = requestAnimationFrame(scan) }
  const mutations = new MutationObserver((records) => {
    for (const record of records) {
      if (record.type === 'childList') { schedule(); return }
      const target = record.target as Element
      if (target.classList.contains('cds--content-switcher-btn')) { schedule(); return }
    }
  })
  mutations.observe(document.body, { subtree: true, childList: true, attributes: true, attributeFilter: ['class'] })
  scan()
  return () => {
    mutations.disconnect()
    resize.disconnect()
    if (frame) cancelAnimationFrame(frame)
  }
}

export function SwitcherThumbs() {
  onMount(() => onCleanup(install()))
  return null
}
