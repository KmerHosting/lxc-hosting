import type { KmerLocale } from '@kmerhosting/i18n'
import { For, Show, createEffect, createSignal, onCleanup, onMount } from 'solid-js'
import { Portal } from 'solid-js/web'

type StackLogo = { name: string; file: string; mono?: boolean }

// What each technology is good at, shown on hover or keyboard focus.
const strengths: Record<string, { en: string; fr: string }> = {
  php: { en: "Runs most of the web, from WordPress to Laravel, on any shared host.", fr: "Fait tourner l’essentiel du web, de WordPress à Laravel, sur tout hébergement mutualisé." },
  javascript: { en: "The language of the browser, and with Node.js of the server too.", fr: "Le langage du navigateur, et avec Node.js celui du serveur." },
  typescript: { en: "JavaScript with types: catches bugs before they ship.", fr: "JavaScript typé : repère les bugs avant la mise en ligne." },
  python: { en: "Readable and versatile: web apps, APIs, data and automation.", fr: "Lisible et polyvalent : web, API, données et automatisation." },
  nodejs: { en: "Fast, event-driven JavaScript for APIs and real-time apps.", fr: "JavaScript rapide et événementiel pour API et temps réel." },
  go: { en: "Compiles to one fast binary, great for APIs and services.", fr: "Compile en un seul binaire rapide, idéal pour les API." },
  ruby: { en: "Elegant and productive, the home of Ruby on Rails.", fr: "Élégant et productif, le langage de Ruby on Rails." },
  java: { en: "Battle-tested and scalable for large business systems.", fr: "Éprouvé et évolutif pour les grands systèmes d’entreprise." },
  rust: { en: "Memory-safe speed with no garbage collector.", fr: "Rapide et sûr en mémoire, sans ramasse-miettes." },
  csharp: { en: "Modern, typed and fast on .NET, across Linux and Windows.", fr: "Moderne, typé et rapide sur .NET, sous Linux comme Windows." },
  kotlin: { en: "Concise, null-safe JVM language for backends and Android.", fr: "Concis et sûr face au null, pour backends et Android." },
  dart: { en: "Powers Flutter: one codebase for web, mobile and desktop.", fr: "Moteur de Flutter : un seul code pour web, mobile et desktop." },
  html5: { en: "The structure of every web page.", fr: "La structure de chaque page web." },
  css3: { en: "Layout, colour and motion for the web.", fr: "Mise en page, couleurs et animations du web." },
  mysql: { en: "The most widely hosted relational database.", fr: "La base relationnelle la plus hébergée au monde." },
  postgresql: { en: "Advanced, standards-compliant SQL with rich data types.", fr: "SQL avancé et conforme aux standards, aux types riches." },
  wordpress: { en: "Powers over 40% of websites, with thousands of plugins.", fr: "Propulse plus de 40 % des sites, avec des milliers d’extensions." },
  laravel: { en: "Expressive PHP framework with auth, queues and ORM built in.", fr: "Framework PHP expressif : auth, files d’attente et ORM inclus." },
  react: { en: "Component-based UI library used by much of the modern web.", fr: "Bibliothèque d’interfaces par composants, partout sur le web moderne." },
  nextjs: { en: "React with server rendering, routing and static export.", fr: "React avec rendu serveur, routage et export statique." },
  vuejs: { en: "Approachable, progressive framework for interactive UIs.", fr: "Framework progressif et accessible pour interfaces interactives." },
  angular: { en: "Full framework for large, structured web applications.", fr: "Framework complet pour grandes applications structurées." },
  django: { en: "Batteries-included Python framework with an admin out of the box.", fr: "Framework Python « tout inclus », avec administration intégrée." },
  flask: { en: "Lightweight Python micro-framework for APIs and small apps.", fr: "Micro-framework Python léger pour API et petites apps." },
  express: { en: "Minimal, flexible web framework for Node.js.", fr: "Framework web minimal et flexible pour Node.js." },
  symfony: { en: "PHP components and framework for long-lived apps.", fr: "Composants et framework PHP pour apps durables." },
  nuxtjs: { en: "Vue with server rendering and file-based routing.", fr: "Vue avec rendu serveur et routage par fichiers." },
  svelte: { en: "Compiles away the framework for tiny, fast pages.", fr: "Compile le framework pour des pages légères et rapides." },
  docker: { en: "Package an app with everything it needs and run it anywhere.", fr: "Emballe une app avec tout le nécessaire, pour l’exécuter partout." },
  nginx: { en: "High-performance web server and reverse proxy.", fr: "Serveur web et reverse proxy très performant." },
  redis: { en: "In-memory store for caching, sessions and queues.", fr: "Stockage en mémoire pour cache, sessions et files." },
  mongodb: { en: "Flexible document database for JSON-shaped data.", fr: "Base orientée documents, flexible pour les données JSON." },
}

// Logos: Devicon 2.16 (MIT License, Copyright (c) 2015 konpa).
const rails: StackLogo[][] = [
  [
    { name: 'PHP', file: 'php' },
    { name: 'JavaScript', file: 'javascript' },
    { name: 'TypeScript', file: 'typescript' },
    { name: 'Python', file: 'python' },
    { name: 'Node.js', file: 'nodejs' },
    { name: 'Go', file: 'go' },
    { name: 'Ruby', file: 'ruby' },
    { name: 'Java', file: 'java' },
    { name: 'Rust', file: 'rust', mono: true },
    { name: 'C#', file: 'csharp' },
    { name: 'Kotlin', file: 'kotlin' },
    { name: 'Dart', file: 'dart' },
    { name: 'HTML', file: 'html5' },
    { name: 'CSS', file: 'css3' },
    { name: 'MySQL', file: 'mysql' },
    { name: 'PostgreSQL', file: 'postgresql' },
  ],
  [
    { name: 'WordPress', file: 'wordpress' },
    { name: 'Laravel', file: 'laravel' },
    { name: 'React', file: 'react' },
    { name: 'Next.js', file: 'nextjs', mono: true },
    { name: 'Vue.js', file: 'vuejs' },
    { name: 'Angular', file: 'angular' },
    { name: 'Django', file: 'django' },
    { name: 'Flask', file: 'flask', mono: true },
    { name: 'Express', file: 'express', mono: true },
    { name: 'Symfony', file: 'symfony', mono: true },
    { name: 'Nuxt', file: 'nuxtjs' },
    { name: 'Svelte', file: 'svelte' },
    { name: 'Docker', file: 'docker' },
    { name: 'Nginx', file: 'nginx' },
    { name: 'Redis', file: 'redis' },
    { name: 'MongoDB', file: 'mongodb' },
  ],
]

const labels: Partial<Record<KmerLocale, string>> & { en: string } = {
  en: 'Languages and frameworks you can host',
  fr: 'Langages et frameworks que vous pouvez héberger',
}

// Two rows of logos that slide in opposite directions as the page scrolls past them.
export function StackRails(props: { locale: KmerLocale }) {
  let section: HTMLElement | undefined
  const tracks: (HTMLUListElement | undefined)[] = []

  onMount(() => {
    if (!section || window.matchMedia('(prefers-reduced-motion: reduce)').matches) return
    const root = section
    let visible = false
    let frame = 0
    const positions: (number | null)[] = rails.map(() => null)

    const tick = () => {
      frame = 0
      const rect = root.getBoundingClientRect()
      const progress = Math.min(1, Math.max(0, (window.innerHeight - rect.top) / (window.innerHeight + rect.height)))
      let moving = false
      tracks.forEach((track, index) => {
        if (!track) return
        const range = Math.max(0, track.scrollWidth - root.clientWidth)
        const target = index % 2 === 0 ? -range * (1 - progress) : -range * progress
        const current = positions[index] ?? target
        const next = current + (target - current) * 0.1
        positions[index] = Math.abs(target - next) < 0.2 ? target : next
        if (positions[index] !== target) moving = true
        track.style.transform = `translate3d(${(positions[index] as number).toFixed(2)}px, 0, 0)`
      })
      // Keep easing towards the target, then rest until the next scroll.
      if (visible && moving) frame = window.requestAnimationFrame(tick)
    }

    const schedule = () => {
      if (visible && !frame) frame = window.requestAnimationFrame(tick)
    }

    const observer = new IntersectionObserver(([entry]) => {
      visible = entry.isIntersecting
      schedule()
    })
    observer.observe(root)
    window.addEventListener('scroll', schedule, { passive: true })
    window.addEventListener('resize', schedule)
    onCleanup(() => {
      observer.disconnect()
      window.removeEventListener('scroll', schedule)
      window.removeEventListener('resize', schedule)
      if (frame) window.cancelAnimationFrame(frame)
    })
  })

  const label = () => labels[props.locale] ?? labels.en
  const strength = (file: string) => (props.locale === 'fr' ? strengths[file]?.fr : strengths[file]?.en) ?? ''
  const [tip, setTip] = createSignal<{ name: string; text: string; left: number; top: number } | null>(null)

  const showTip = (element: HTMLElement, name: string, file: string) => {
    const text = strength(file)
    if (!text) return
    const rect = element.getBoundingClientRect()
    // Keep the 16rem tooltip fully on screen near the edges.
    const left = Math.min(window.innerWidth - 140, Math.max(140, rect.left + rect.width / 2))
    setTip({ name, text, left, top: rect.top })
  }

  createEffect(() => {
    if (!tip()) return
    const hide = () => setTip(null)
    window.addEventListener('scroll', hide, { passive: true })
    onCleanup(() => window.removeEventListener('scroll', hide))
  })

  return (
    <section ref={section} class="stack-rails" aria-label={label()}>
      <For each={rails}>
        {(logos, railIndex) => (
          <div class="stack-rails__rail">
            <ul ref={(element) => { tracks[railIndex()] = element }} class="stack-rails__track">
              <For each={logos}>
                {(logo) => (
                  <li
                    class="stack-rails__item"
                    tabIndex={0}
                    aria-label={`${logo.name}: ${strength(logo.file)}`}
                    onPointerEnter={(event) => showTip(event.currentTarget, logo.name, logo.file)}
                    onPointerLeave={() => setTip(null)}
                    onFocus={(event) => showTip(event.currentTarget, logo.name, logo.file)}
                    onBlur={() => setTip(null)}
                  >
                    <span class="stack-rails__tile">
                      <img
                        class={`stack-rails__logo${logo.mono ? ' stack-rails__logo--mono' : ''}`}
                        src={`/stack-logos/${logo.file}.svg`}
                        alt=""
                        width="40"
                        height="40"
                        loading="lazy"
                        decoding="async"
                      />
                    </span>
                    <span class="stack-rails__name">{logo.name}</span>
                  </li>
                )}
              </For>
            </ul>
          </div>
        )}
      </For>
      {/* Rendered on <body>: the page wrapper is transformed, which would offset a fixed tooltip. */}
      <Show when={tip()}>
        {(current) => (
          <Portal mount={document.body}>
            <div class="stack-rails__tip" role="tooltip" style={{ left: `${current().left}px`, top: `${current().top}px` }}>
              <strong>{current().name}</strong>
              <span>{current().text}</span>
            </div>
          </Portal>
        )}
      </Show>
    </section>
  )
}
