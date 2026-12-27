import { say } from "@/portal-text";
import type { KmerLocale } from '@/lib/locales'
import { For, Show, createEffect, createSignal, onCleanup, onMount } from 'solid-js'
import { Portal } from 'solid-js/web'

type StackLogo = { name: string; file: string; mono?: boolean }

// What each technology is good at, shown on hover or keyboard focus.
const strengths: Record<string, { en: string; fr: string; 'zh-Hans': string; 'zh-Hant': string }> = {
  php: { en: "Runs most of the web, from WordPress to Laravel, on any shared host.", fr: "Fait tourner l’essentiel du web, de WordPress à Laravel, sur tout hébergement mutualisé.", 'zh-Hans': '驱动着大部分网站，从 WordPress 到 Laravel，可在任何共享主机上运行。', 'zh-Hant': '支撐著大部分網站，從 WordPress 到 Laravel，可在任何共享主機上執行。' },
  javascript: { en: "The language of the browser, and with Node.js of the server too.", fr: "Le langage du navigateur, et avec Node.js celui du serveur.", 'zh-Hans': '浏览器的语言，借助 Node.js 也是服务器的语言。', 'zh-Hant': '瀏覽器的語言，藉由 Node.js 也是伺服器的語言。' },
  typescript: { en: "JavaScript with types: catches bugs before they ship.", fr: "JavaScript typé : repère les bugs avant la mise en ligne.", 'zh-Hans': '带类型的 JavaScript：在上线前发现错误。', 'zh-Hant': '具類型的 JavaScript：在上線前發現錯誤。' },
  python: { en: "Readable and versatile: web apps, APIs, data and automation.", fr: "Lisible et polyvalent : web, API, données et automatisation.", 'zh-Hans': '易读且用途广泛：网站、API、数据和自动化。', 'zh-Hant': '易讀且用途廣泛：網站、API、資料和自動化。' },
  nodejs: { en: "Fast, event-driven JavaScript for APIs and real-time apps.", fr: "JavaScript rapide et événementiel pour API et temps réel.", 'zh-Hans': '快速、事件驱动的 JavaScript，适合 API 和实时应用。', 'zh-Hant': '快速、事件驅動的 JavaScript，適合 API 和即時應用程式。' },
  go: { en: "Compiles to one fast binary, great for APIs and services.", fr: "Compile en un seul binaire rapide, idéal pour les API.", 'zh-Hans': '编译成一个快速的二进制文件，非常适合 API 和服务。', 'zh-Hant': '編譯成一個快速的二進位檔案，非常適合 API 和服務。' },
  ruby: { en: "Elegant and productive, the home of Ruby on Rails.", fr: "Élégant et productif, le langage de Ruby on Rails.", 'zh-Hans': '优雅高效，Ruby on Rails 的家园。', 'zh-Hant': '優雅高效，Ruby on Rails 的家園。' },
  java: { en: "Battle-tested and scalable for large business systems.", fr: "Éprouvé et évolutif pour les grands systèmes d’entreprise.", 'zh-Hans': '久经考验、可扩展，适合大型企业系统。', 'zh-Hant': '久經考驗、可擴充，適合大型企業系統。' },
  rust: { en: "Memory-safe speed with no garbage collector.", fr: "Rapide et sûr en mémoire, sans ramasse-miettes.", 'zh-Hans': '内存安全的高速语言，没有垃圾回收器。', 'zh-Hant': '記憶體安全的高速語言，沒有垃圾回收器。' },
  csharp: { en: "Modern, typed and fast on .NET, across Linux and Windows.", fr: "Moderne, typé et rapide sur .NET, sous Linux comme Windows.", 'zh-Hans': '现代、强类型、在 .NET 上高速运行，支持 Linux 和 Windows。', 'zh-Hant': '現代、強類型、在 .NET 上高速執行，支援 Linux 和 Windows。' },
  kotlin: { en: "Concise, null-safe JVM language for backends and Android.", fr: "Concis et sûr face au null, pour backends et Android.", 'zh-Hans': '简洁、空安全的 JVM 语言，适合后端和 Android。', 'zh-Hant': '簡潔、空安全的 JVM 語言，適合後端和 Android。' },
  dart: { en: "Powers Flutter: one codebase for web, mobile and desktop.", fr: "Moteur de Flutter : un seul code pour web, mobile et desktop.", 'zh-Hans': 'Flutter 的基础：一套代码覆盖网页、移动端和桌面端。', 'zh-Hant': 'Flutter 的基礎：一套程式碼涵蓋網頁、行動裝置和桌面。' },
  html5: { en: "The structure of every web page.", fr: "La structure de chaque page web.", 'zh-Hans': '每个网页的结构。', 'zh-Hant': '每個網頁的結構。' },
  css3: { en: "Layout, colour and motion for the web.", fr: "Mise en page, couleurs et animations du web.", 'zh-Hans': '网页的布局、颜色和动效。', 'zh-Hant': '網頁的版面、顏色和動態效果。' },
  mysql: { en: "The most widely hosted relational database.", fr: "La base relationnelle la plus hébergée au monde.", 'zh-Hans': '托管最广泛的关系型数据库。', 'zh-Hant': '託管最廣泛的關聯式資料庫。' },
  postgresql: { en: "Advanced, standards-compliant SQL with rich data types.", fr: "SQL avancé et conforme aux standards, aux types riches.", 'zh-Hans': '先进、符合标准的 SQL，数据类型丰富。', 'zh-Hant': '先進、符合標準的 SQL，資料類型豐富。' },
  wordpress: { en: "Powers over 40% of websites, with thousands of plugins.", fr: "Propulse plus de 40 % des sites, avec des milliers d’extensions.", 'zh-Hans': '驱动着超过 40% 的网站，拥有数千款插件。', 'zh-Hant': '支撐著超過 40% 的網站，擁有數千款外掛。' },
  laravel: { en: "Expressive PHP framework with auth, queues and ORM built in.", fr: "Framework PHP expressif : auth, files d’attente et ORM inclus.", 'zh-Hans': '表达力强的 PHP 框架，内置认证、队列和 ORM。', 'zh-Hant': '語法優雅的 PHP 框架，內建驗證、佇列和 ORM。' },
  react: { en: "Component-based UI library used by much of the modern web.", fr: "Bibliothèque d’interfaces par composants, partout sur le web moderne.", 'zh-Hans': '基于组件的 UI 库，被大量现代网站使用。', 'zh-Hant': '基於元件的 UI 函式庫，被大量現代網站使用。' },
  nextjs: { en: "React with server rendering, routing and static export.", fr: "React avec rendu serveur, routage et export statique.", 'zh-Hans': '支持服务端渲染、路由和静态导出的 React。', 'zh-Hant': '支援伺服器端渲染、路由和靜態匯出的 React。' },
  vuejs: { en: "Approachable, progressive framework for interactive UIs.", fr: "Framework progressif et accessible pour interfaces interactives.", 'zh-Hans': '易上手的渐进式框架，适合交互式界面。', 'zh-Hant': '易上手的漸進式框架，適合互動式介面。' },
  angular: { en: "Full framework for large, structured web applications.", fr: "Framework complet pour grandes applications structurées.", 'zh-Hans': '适合大型、结构化 Web 应用的完整框架。', 'zh-Hant': '適合大型、結構化 Web 應用程式的完整框架。' },
  django: { en: "Batteries-included Python framework with an admin out of the box.", fr: "Framework Python « tout inclus », avec administration intégrée.", 'zh-Hans': '功能齐全的 Python 框架，自带管理后台。', 'zh-Hant': '功能齊全的 Python 框架，自帶管理後台。' },
  flask: { en: "Lightweight Python micro-framework for APIs and small apps.", fr: "Micro-framework Python léger pour API et petites apps.", 'zh-Hans': '轻量的 Python 微框架，适合 API 和小型应用。', 'zh-Hant': '輕量的 Python 微框架，適合 API 和小型應用程式。' },
  express: { en: "Minimal, flexible web framework for Node.js.", fr: "Framework web minimal et flexible pour Node.js.", 'zh-Hans': '简洁灵活的 Node.js Web 框架。', 'zh-Hant': '簡潔靈活的 Node.js Web 框架。' },
  symfony: { en: "PHP components and framework for long-lived apps.", fr: "Composants et framework PHP pour apps durables.", 'zh-Hans': 'PHP 组件和框架，适合长期维护的应用。', 'zh-Hant': 'PHP 元件和框架，適合長期維護的應用程式。' },
  nuxtjs: { en: "Vue with server rendering and file-based routing.", fr: "Vue avec rendu serveur et routage par fichiers.", 'zh-Hans': '支持服务端渲染和基于文件路由的 Vue。', 'zh-Hant': '支援伺服器端渲染和基於檔案路由的 Vue。' },
  svelte: { en: "Compiles away the framework for tiny, fast pages.", fr: "Compile le framework pour des pages légères et rapides.", 'zh-Hans': '在编译时去掉框架，页面小而快。', 'zh-Hant': '在編譯時去掉框架，頁面小而快。' },
  docker: { en: "Package an app with everything it needs and run it anywhere.", fr: "Emballe une app avec tout le nécessaire, pour l’exécuter partout.", 'zh-Hans': '把应用及其所需的一切打包，在任何地方运行。', 'zh-Hant': '把應用程式及其所需的一切打包，在任何地方執行。' },
  nginx: { en: "High-performance web server and reverse proxy.", fr: "Serveur web et reverse proxy très performant.", 'zh-Hans': '高性能 Web 服务器和反向代理。', 'zh-Hant': '高效能 Web 伺服器和反向代理。' },
  redis: { en: "In-memory store for caching, sessions and queues.", fr: "Stockage en mémoire pour cache, sessions et files.", 'zh-Hans': '用于缓存、会话和队列的内存存储。', 'zh-Hant': '用於快取、工作階段和佇列的記憶體式儲存。' },
  mongodb: { en: "Flexible document database for JSON-shaped data.", fr: "Base orientée documents, flexible pour les données JSON.", 'zh-Hans': '灵活的文档数据库，适合 JSON 结构的数据。', 'zh-Hant': '靈活的文件資料庫，適合 JSON 結構的資料。' },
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
  'zh-Hans': '您可以托管的语言和框架',
  'zh-Hant': '您可以託管的語言和框架',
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
  const strength = (file: string) => strengths[file]?.[props.locale as 'en'] ?? say(strengths[file]?.en ?? '')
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
