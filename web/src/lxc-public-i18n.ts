import { locale } from "./locale";
import { normalizeLocale, type KmerLocale } from "./lib/locales";
import { COMPLETE_LXC_PUBLIC } from "./complete-i18n";

type PublicCopy = {
  lxc: {
    title: string;
    lead: string;
    what: string;
    whatBody: string;
    docker: string;
    dockerBody: string;
    kvm: string;
    kvmBody: string;
    choose: string;
    chooseItems: string[];
    instead: string;
    insteadItems: string[];
    comparison: string;
  };
  comparison: {
    title: string;
    lead: string;
    feature: string;
    offer: string;
    chooseLxc: string;
    chooseKvm: string;
    lxcItems: string[];
    kvmItems: string[];
    plans: string;
  };
  distributions: {
    title: string;
    lead: string;
    deploy: string;
    release: string;
    variant: string;
    alias: string;
    source: string;
    useCases: string;
  };
};

const en: PublicCopy = {
  lxc: {
    title: "LXC, explained.",
    lead: "A short, honest tour of Linux container servers — what they are, what they aren't, and when to pick one.",
    what: "What LXC is",
    whatBody:
      "LXC (Linux Containers) runs a full, isolated Linux userspace on a shared host kernel. From inside your server, it looks and behaves like a regular Linux box: systemd, apt or dnf, cron, SSH, ufw, Docker — all work.",
    docker: "How LXC differs from Docker",
    dockerBody:
      "Docker containers wrap a single process. LXC containers wrap a full operating system. You can install packages, run multiple services, keep state, and treat it exactly like a small VM.",
    kvm: "How LXC differs from KVM",
    kvmBody:
      "KVM emulates the entire hardware stack, including a per-guest kernel. LXC shares the host kernel — that's why LXC is faster, cheaper and more efficient, and also why you cannot run a custom kernel or Windows on LXC.",
    choose: "When LXC is the right choice",
    chooseItems: [
      "Websites, blogs, static and dynamic apps",
      "APIs and microservices",
      "Discord / Telegram bots and cron workers",
      "Development and staging environments",
      "Learning Linux, running a small game server",
    ],
    instead: "When you should pick KVM instead",
    insteadItems: [
      "You need a custom Linux kernel or kernel modules",
      "You need to run Windows or a non-Linux OS",
      "You need nested virtualization",
    ],
    comparison: "See the full LXC vs KVM comparison",
  },
  comparison: {
    title: "LXC vs KVM",
    lead: "VPS Hosting (LXC) offers LXC only. Here's what that means, honestly.",
    feature: "Feature",
    offer: "LXC (what we offer)",
    chooseLxc: "Choose LXC when…",
    chooseKvm: "Choose KVM when…",
    lxcItems: [
      "You're running standard Linux workloads",
      "You want low monthly cost",
      "You want fast provisioning and reboots",
      "You're happy with the host kernel",
    ],
    kvmItems: [
      "You need a custom or older Linux kernel",
      "You need Windows Server or *BSD",
      "You need nested virtualization",
      "You need hardware-level isolation",
    ],
    plans: "See LXC plans",
  },
  distributions: {
    title: "Available distributions",
    lead: "Choose the Linux base that matches your app, package ecosystem and operational habits.",
    deploy: "Deploy server",
    release: "Release",
    variant: "Variant",
    alias: "Alias",
    source: "Source",
    useCases: "Use cases",
  },
};

type PublicCopyOverride = {
  lxc?: Partial<PublicCopy["lxc"]>;
  comparison?: Partial<PublicCopy["comparison"]>;
  distributions?: Partial<PublicCopy["distributions"]>;
};
const overrides: Partial<Record<KmerLocale, PublicCopyOverride>> = {
  fr: {
    lxc: {
      title: "LXC expliqué.",
      lead: "Une présentation honnête des serveurs conteneurisés Linux : ce qu’ils sont, ce qu’ils ne sont pas et quand les choisir.",
      what: "Qu’est-ce que LXC ?",
      docker: "Différences entre LXC et Docker",
      kvm: "Différences entre LXC et KVM",
      choose: "Quand choisir LXC",
      instead: "Quand choisir KVM",
      comparison: "Voir la comparaison complète LXC/KVM",
      chooseItems: [
        "Sites web, blogs et applications statiques ou dynamiques",
        "API et microservices",
        "Bots Discord/Telegram et tâches cron",
        "Environnements de développement et de staging",
        "Apprentissage de Linux et petits serveurs de jeu",
      ],
      insteadItems: [
        "Vous avez besoin d’un noyau Linux personnalisé ou de modules noyau",
        "Vous devez exécuter Windows ou un OS non Linux",
        "Vous avez besoin de virtualisation imbriquée",
      ],
    },
    comparison: {
      title: "LXC ou KVM",
      lead: "VPS Hosting (LXC) propose uniquement LXC. Voici ce que cela signifie, en toute transparence.",
      feature: "Fonctionnalité",
      offer: "LXC (notre offre)",
      chooseLxc: "Choisissez LXC si…",
      chooseKvm: "Choisissez KVM si…",
      lxcItems: [
        "Vous exécutez des charges Linux standard",
        "Vous voulez un coût mensuel réduit",
        "Vous voulez un déploiement et des redémarrages rapides",
        "Le noyau de l’hôte vous convient",
      ],
      kvmItems: [
        "Vous avez besoin d’un noyau Linux personnalisé ou ancien",
        "Vous devez exécuter Windows Server ou *BSD",
        "Vous avez besoin de virtualisation imbriquée",
        "Vous avez besoin d’une isolation matérielle",
      ],
      plans: "Voir les forfaits LXC",
    },
    distributions: {
      title: "Distributions disponibles",
      lead: "Choisissez la base Linux adaptée à votre application, votre écosystème de paquets et vos habitudes d’exploitation.",
      deploy: "Déployer un serveur",
      release: "Version",
      variant: "Variante",
      alias: "Alias",
      source: "Source",
      useCases: "Cas d’usage",
    },
  },
  es: {
    lxc: {
      title: "LXC explicado.",
      lead: "Una presentación breve y honesta de los servidores contenedores Linux: qué son, qué no son y cuándo elegirlos.",
      what: "Qué es LXC",
      docker: "Diferencias entre LXC y Docker",
      kvm: "Diferencias entre LXC y KVM",
      choose: "Cuándo elegir LXC",
      instead: "Cuándo elegir KVM",
      comparison: "Ver la comparación completa entre LXC y KVM",
      chooseItems: [
        "Sitios web, blogs y aplicaciones estáticas o dinámicas",
        "API y microservicios",
        "Bots de Discord/Telegram y tareas cron",
        "Entornos de desarrollo y staging",
        "Aprender Linux y ejecutar un servidor de juegos pequeño",
      ],
      insteadItems: [
        "Necesitas un kernel Linux personalizado o módulos",
        "Necesitas ejecutar Windows u otro sistema no Linux",
        "Necesitas virtualización anidada",
      ],
    },
    comparison: {
      title: "LXC frente a KVM",
      lead: "VPS Hosting (LXC) ofrece solo LXC. Esto es lo que significa, con transparencia.",
      feature: "Característica",
      offer: "LXC (lo que ofrecemos)",
      chooseLxc: "Elige LXC cuando…",
      chooseKvm: "Elige KVM cuando…",
      lxcItems: [
        "Ejecutas cargas Linux estándar",
        "Quieres un coste mensual bajo",
        "Quieres aprovisionamiento y reinicios rápidos",
        "Te sirve el kernel del host",
      ],
      kvmItems: [
        "Necesitas un kernel Linux personalizado o antiguo",
        "Necesitas Windows Server o *BSD",
        "Necesitas virtualización anidada",
        "Necesitas aislamiento a nivel de hardware",
      ],
      plans: "Ver planes LXC",
    },
    distributions: {
      title: "Distribuciones disponibles",
      lead: "Elige la base Linux que encaje con tu aplicación, ecosistema de paquetes y forma de trabajar.",
      deploy: "Desplegar servidor",
      release: "Versión",
      variant: "Variante",
      alias: "Alias",
      source: "Origen",
      useCases: "Casos de uso",
    },
  },
  de: {
    lxc: {
      title: "LXC erklärt.",
      lead: "Ein kurzer, ehrlicher Überblick über Linux-Container: was sie sind, was sie nicht sind und wann sie passen.",
      what: "Was ist LXC?",
      docker: "LXC und Docker im Vergleich",
      kvm: "LXC und KVM im Vergleich",
      choose: "Wann LXC die richtige Wahl ist",
      instead: "Wann Sie KVM wählen sollten",
      comparison: "Den vollständigen LXC-KVM-Vergleich ansehen",
      chooseItems: [
        "Websites, Blogs sowie statische und dynamische Apps",
        "APIs und Microservices",
        "Discord-/Telegram-Bots und Cron-Worker",
        "Entwicklungs- und Staging-Umgebungen",
        "Linux lernen oder einen kleinen Gameserver betreiben",
      ],
      insteadItems: [
        "Sie einen eigenen Linux-Kernel oder Kernelmodule benötigen",
        "Sie Windows oder ein Nicht-Linux-OS ausführen müssen",
        "Sie verschachtelte Virtualisierung benötigen",
      ],
    },
    comparison: {
      title: "LXC vs. KVM",
      lead: "VPS Hosting (LXC) bietet nur LXC. Das bedeutet es – transparent erklärt.",
      feature: "Funktion",
      offer: "LXC (unser Angebot)",
      chooseLxc: "LXC wählen, wenn…",
      chooseKvm: "KVM wählen, wenn…",
      lxcItems: [
        "Sie normale Linux-Workloads ausführen",
        "Sie geringe monatliche Kosten möchten",
        "Sie schnelle Bereitstellung und Neustarts möchten",
        "Der Host-Kernel ausreicht",
      ],
      kvmItems: [
        "Sie einen eigenen oder älteren Linux-Kernel benötigen",
        "Sie Windows Server oder *BSD benötigen",
        "Sie verschachtelte Virtualisierung benötigen",
        "Sie Hardware-Isolation benötigen",
      ],
      plans: "LXC-Pakete ansehen",
    },
    distributions: {
      title: "Verfügbare Distributionen",
      lead: "Wählen Sie die Linux-Basis passend zu Ihrer Anwendung, Paketlandschaft und Arbeitsweise.",
      deploy: "Server bereitstellen",
      release: "Version",
      variant: "Variante",
      alias: "Alias",
      source: "Quelle",
      useCases: "Einsatzbereiche",
    },
  },
  "zh-Hans": {
    lxc: {
      title: "LXC 说明",
      lead: "简明、诚实地介绍 Linux 容器服务器：它们是什么、不是什么，以及何时适合使用。",
      what: "什么是 LXC",
      docker: "LXC 与 Docker 的区别",
      kvm: "LXC 与 KVM 的区别",
      choose: "适合选择 LXC 的情况",
      instead: "应选择 KVM 的情况",
      comparison: "查看完整的 LXC 与 KVM 对比",
      chooseItems: [
        "网站、博客以及静态和动态应用",
        "API 和微服务",
        "Discord/Telegram 机器人和 cron 任务",
        "开发和预发布环境",
        "学习 Linux 或运行小型游戏服务器",
      ],
      insteadItems: [
        "需要自定义 Linux 内核或内核模块",
        "需要运行 Windows 或非 Linux 系统",
        "需要嵌套虚拟化",
      ],
    },
    comparison: {
      title: "LXC 与 KVM",
      lead: "VPS Hosting (LXC) 仅提供 LXC。以下是透明说明。",
      feature: "功能",
      offer: "LXC（我们提供）",
      chooseLxc: "在以下情况选择 LXC…",
      chooseKvm: "在以下情况选择 KVM…",
      lxcItems: [
        "运行标准 Linux 工作负载",
        "希望降低月度成本",
        "需要快速部署和重启",
        "可以使用主机内核",
      ],
      kvmItems: [
        "需要自定义或旧版 Linux 内核",
        "需要 Windows Server 或 *BSD",
        "需要嵌套虚拟化",
        "需要硬件级隔离",
      ],
      plans: "查看 LXC 套餐",
    },
    distributions: {
      title: "可用发行版",
      lead: "选择适合应用、软件包生态和运维习惯的 Linux 基础镜像。",
      deploy: "部署服务器",
      release: "版本",
      variant: "变体",
      alias: "别名",
      source: "来源",
      useCases: "适用场景",
    },
  },
  "zh-Hant": {
    lxc: {
      title: "LXC 說明",
      lead: "簡明、誠實地介紹 Linux 容器伺服器：它們是什麼、不是什麼，以及何時適合使用。",
      what: "什麼是 LXC",
      docker: "LXC 與 Docker 的區別",
      kvm: "LXC 與 KVM 的區別",
      choose: "適合選擇 LXC 的情況",
      instead: "應選擇 KVM 的情況",
      comparison: "查看完整的 LXC 與 KVM 對比",
      chooseItems: [
        "網站、部落格以及靜態和動態應用程式",
        "API 和微服務",
        "Discord/Telegram 機器人和 cron 任務",
        "開發和預備環境",
        "學習 Linux 或執行小型遊戲伺服器",
      ],
      insteadItems: [
        "需要自訂 Linux 核心或核心模組",
        "需要執行 Windows 或非 Linux 系統",
        "需要巢狀虛擬化",
      ],
    },
    comparison: {
      title: "LXC 與 KVM",
      lead: "VPS Hosting (LXC) 僅提供 LXC。以下是透明說明。",
      feature: "功能",
      offer: "LXC（我們提供）",
      chooseLxc: "在以下情況選擇 LXC…",
      chooseKvm: "在以下情況選擇 KVM…",
      lxcItems: [
        "執行標準 Linux 工作負載",
        "希望降低每月成本",
        "需要快速部署和重新啟動",
        "可以使用主機核心",
      ],
      kvmItems: [
        "需要自訂或舊版 Linux 核心",
        "需要 Windows Server 或 *BSD",
        "需要巢狀虛擬化",
        "需要硬體級隔離",
      ],
      plans: "查看 LXC 方案",
    },
    distributions: {
      title: "可用發行版",
      lead: "選擇適合應用程式、套件生態和維運習慣的 Linux 基礎映像檔。",
      deploy: "部署伺服器",
      release: "版本",
      variant: "變體",
      alias: "別名",
      source: "來源",
      useCases: "適用場景",
    },
  },
  ar: {
    lxc: {
      title: "شرح LXC",
      lead: "جولة قصيرة وصادقة في خوادم حاويات Linux: ما هي وما ليست عليه ومتى تختارها.",
      what: "ما هو LXC؟",
      docker: "كيف يختلف LXC عن Docker",
      kvm: "كيف يختلف LXC عن KVM",
      choose: "متى يكون LXC مناسبًا",
      instead: "متى تختار KVM",
      comparison: "عرض المقارنة الكاملة بين LXC وKVM",
      chooseItems: [
        "المواقع والمدونات والتطبيقات الثابتة والديناميكية",
        "واجهات API والخدمات المصغرة",
        "روبوتات Discord وTelegram ومهام cron",
        "بيئات التطوير والتجهيز",
        "تعلم Linux وتشغيل خادم ألعاب صغير",
      ],
      insteadItems: [
        "تحتاج إلى نواة Linux مخصصة أو وحدات نواة",
        "تحتاج إلى تشغيل Windows أو نظام غير Linux",
        "تحتاج إلى المحاكاة الافتراضية المتداخلة",
      ],
    },
    comparison: {
      title: "LXC مقابل KVM",
      lead: "يقدم VPS Hosting (LXC) خدمة LXC فقط. إليك ما يعنيه ذلك بوضوح.",
      feature: "الميزة",
      offer: "LXC (ما نقدمه)",
      chooseLxc: "اختر LXC عندما…",
      chooseKvm: "اختر KVM عندما…",
      lxcItems: [
        "تشغل أحمال Linux عادية",
        "تريد تكلفة شهرية منخفضة",
        "تريد نشرًا وإعادة تشغيل سريعين",
        "تناسبك نواة المضيف",
      ],
      kvmItems: [
        "تحتاج إلى نواة Linux مخصصة أو قديمة",
        "تحتاج إلى Windows Server أو *BSD",
        "تحتاج إلى محاكاة افتراضية متداخلة",
        "تحتاج إلى عزل على مستوى العتاد",
      ],
      plans: "عرض خطط LXC",
    },
    distributions: {
      title: "التوزيعات المتاحة",
      lead: "اختر أساس Linux المناسب لتطبيقك ونظام الحزم وعادات التشغيل لديك.",
      deploy: "نشر الخادم",
      release: "الإصدار",
      variant: "النسخة",
      alias: "الاسم المستعار",
      source: "المصدر",
      useCases: "حالات الاستخدام",
    },
  },
  ur: {
    lxc: {
      title: "LXC کی وضاحت",
      lead: "Linux کنٹینر سرورز کا مختصر اور واضح تعارف: یہ کیا ہیں، کیا نہیں اور کب منتخب کریں۔",
      what: "LXC کیا ہے؟",
      docker: "LXC اور Docker میں فرق",
      kvm: "LXC اور KVM میں فرق",
      choose: "LXC کب منتخب کریں",
      instead: "KVM کب منتخب کریں",
      comparison: "LXC اور KVM کا مکمل موازنہ دیکھیں",
      chooseItems: [
        "ویب سائٹس، بلاگز اور جامد یا متحرک ایپس",
        "APIs اور microservices",
        "Discord/Telegram bots اور cron workers",
        "ترقی اور staging کے ماحول",
        "Linux سیکھنا یا چھوٹا game server چلانا",
      ],
      insteadItems: [
        "حسب ضرورت Linux kernel یا modules درکار ہوں",
        "Windows یا غیر Linux OS چلانا ہو",
        "nested virtualization درکار ہو",
      ],
    },
    comparison: {
      title: "LXC بمقابلہ KVM",
      lead: "VPS Hosting (LXC) صرف LXC فراہم کرتا ہے؛ اس کا مطلب واضح طور پر یہ ہے۔",
      feature: "خصوصیت",
      offer: "LXC (ہماری پیشکش)",
      chooseLxc: "LXC منتخب کریں جب…",
      chooseKvm: "KVM منتخب کریں جب…",
      lxcItems: [
        "معیاری Linux workloads چلا رہے ہوں",
        "کم ماہانہ لاگت چاہتے ہوں",
        "تیز provisioning اور reboot چاہتے ہوں",
        "host kernel مناسب ہو",
      ],
      kvmItems: [
        "حسب ضرورت یا پرانا Linux kernel چاہیے",
        "Windows Server یا *BSD چاہیے",
        "nested virtualization چاہیے",
        "hardware-level isolation چاہیے",
      ],
      plans: "LXC پلان دیکھیں",
    },
    distributions: {
      title: "دستیاب distributions",
      lead: "اپنی ایپ، package ecosystem اور operational عادات کے مطابق Linux base منتخب کریں۔",
      deploy: "سرور تعینات کریں",
      release: "ریلیز",
      variant: "قسم",
      alias: "عرف",
      source: "ماخذ",
      useCases: "استعمال کی مثالیں",
    },
  },
  fa: {
    lxc: {
      title: "LXC چیست؟",
      lead: "معرفی کوتاه و صادقانه سرورهای کانتینری Linux؛ چیستی، محدودیت‌ها و زمان مناسب انتخاب آن‌ها.",
      what: "LXC چیست",
      docker: "تفاوت LXC و Docker",
      kvm: "تفاوت LXC و KVM",
      choose: "چه زمانی LXC مناسب است",
      instead: "چه زمانی KVM را انتخاب کنید",
      comparison: "مقایسه کامل LXC و KVM",
      chooseItems: [
        "وب‌سایت‌ها، وبلاگ‌ها و برنامه‌های ایستا و پویا",
        "APIها و میکروسرویس‌ها",
        "ربات‌های Discord/Telegram و کارهای cron",
        "محیط‌های توسعه و staging",
        "یادگیری Linux و اجرای سرور بازی کوچک",
      ],
      insteadItems: [
        "به هسته Linux سفارشی یا ماژول‌های هسته نیاز دارید",
        "باید Windows یا سیستم‌عامل غیر Linux اجرا کنید",
        "به مجازی‌سازی تو در تو نیاز دارید",
      ],
    },
    comparison: {
      title: "LXC در برابر KVM",
      lead: "VPS Hosting (LXC) فقط LXC ارائه می‌دهد؛ این موضوع را شفاف توضیح می‌دهیم.",
      feature: "ویژگی",
      offer: "LXC (ارائه ما)",
      chooseLxc: "در این موارد LXC را انتخاب کنید…",
      chooseKvm: "در این موارد KVM را انتخاب کنید…",
      lxcItems: [
        "بارهای کاری استاندارد Linux دارید",
        "هزینه ماهانه کم می‌خواهید",
        "استقرار و راه‌اندازی مجدد سریع می‌خواهید",
        "هسته میزبان برایتان کافی است",
      ],
      kvmItems: [
        "به هسته سفارشی یا قدیمی Linux نیاز دارید",
        "به Windows Server یا *BSD نیاز دارید",
        "به مجازی‌سازی تو در تو نیاز دارید",
        "به جداسازی سخت‌افزاری نیاز دارید",
      ],
      plans: "مشاهده طرح‌های LXC",
    },
    distributions: {
      title: "توزیع‌های در دسترس",
      lead: "پایه Linux مناسب برنامه، اکوسیستم بسته‌ها و روش عملیاتی خود را انتخاب کنید.",
      deploy: "استقرار سرور",
      release: "انتشار",
      variant: "گونه",
      alias: "نام مستعار",
      source: "منبع",
      useCases: "موارد استفاده",
    },
  },
  pt: {
    lxc: { title: "LXC explicado.", lead: "Uma visão curta e honesta dos servidores Linux em contentores: o que são, o que não são e quando escolhê-los.", what: "O que é LXC", whatBody: "O LXC (Linux Containers) executa um espaço de utilizador Linux completo e isolado sobre um kernel partilhado. No interior, funciona como um servidor Linux normal: systemd, apt ou dnf, cron, SSH, ufw e Docker funcionam.", docker: "Como o LXC difere do Docker", dockerBody: "Os contentores Docker envolvem um único processo; os contentores LXC envolvem um sistema operativo completo. Pode instalar pacotes, executar vários serviços e manter o estado como numa pequena VM.", kvm: "Como o LXC difere do KVM", kvmBody: "O KVM emula todo o hardware e fornece um kernel por convidado. O LXC partilha o kernel do anfitrião, sendo mais rápido e económico, mas não permitindo um kernel personalizado nem Windows.", choose: "Quando escolher LXC", chooseItems: ["Sites, blogs e aplicações estáticas ou dinâmicas", "APIs e microsserviços", "Bots de Discord/Telegram e tarefas cron", "Ambientes de desenvolvimento e staging", "Aprender Linux ou executar um pequeno servidor de jogos"], instead: "Quando escolher KVM", insteadItems: ["Precisa de um kernel Linux personalizado ou módulos de kernel", "Precisa de executar Windows ou um sistema não Linux", "Precisa de virtualização aninhada"], comparison: "Ver a comparação completa entre LXC e KVM" },
    comparison: { title: "LXC ou KVM", lead: "O VPS Hosting (LXC) oferece LXC. Veja claramente o que isso significa.", feature: "Funcionalidade", offer: "LXC (a nossa oferta)", chooseLxc: "Escolha LXC quando…", chooseKvm: "Escolha KVM quando…", lxcItems: ["Executa cargas Linux normais", "Quer um custo mensal reduzido", "Quer provisionamento e reinícios rápidos", "O kernel do anfitrião é suficiente"], kvmItems: ["Precisa de um kernel Linux personalizado ou antigo", "Precisa de Windows Server ou *BSD", "Precisa de virtualização aninhada", "Precisa de isolamento ao nível do hardware"], plans: "Ver planos LXC" },
    distributions: { title: "Distribuições disponíveis", lead: "Escolha a base Linux adequada à sua aplicação, ao ecossistema de pacotes e à sua forma de operar.", deploy: "Implementar servidor", release: "Versão", variant: "Variante", alias: "Alias", source: "Origem", useCases: "Casos de utilização" },
  },
  hi: {
    lxc: { title: "LXC समझाया गया", lead: "Linux कंटेनर सर्वरों का संक्षिप्त और स्पष्ट परिचय—वे क्या हैं, क्या नहीं हैं और कब चुनें।", what: "LXC क्या है", whatBody: "LXC (Linux Containers) साझा होस्ट कर्नेल पर एक पूर्ण और पृथक Linux userspace चलाता है। सर्वर के अंदर यह सामान्य Linux मशीन जैसा काम करता है: systemd, apt या dnf, cron, SSH, ufw और Docker काम करते हैं।", docker: "LXC और Docker में अंतर", dockerBody: "Docker कंटेनर एक प्रक्रिया को पैक करते हैं, जबकि LXC कंटेनर पूरा ऑपरेटिंग सिस्टम चलाते हैं। आप पैकेज इंस्टॉल कर सकते हैं, कई सेवाएँ चला सकते हैं और स्थिति बनाए रख सकते हैं।", kvm: "LXC और KVM में अंतर", kvmBody: "KVM पूरे हार्डवेयर और प्रत्येक अतिथि कर्नेल का अनुकरण करता है। LXC होस्ट कर्नेल साझा करता है, इसलिए तेज़ और किफायती है, लेकिन कस्टम कर्नेल या Windows नहीं चला सकता।", choose: "LXC कब चुनें", chooseItems: ["वेबसाइट, ब्लॉग और स्थिर या गतिशील ऐप", "API और माइक्रोसर्विस", "Discord/Telegram बॉट और cron कार्य", "डेवलपमेंट और staging वातावरण", "Linux सीखना या छोटा गेम सर्वर चलाना"], instead: "KVM कब चुनें", insteadItems: ["कस्टम Linux कर्नेल या कर्नेल मॉड्यूल चाहिए", "Windows या गैर-Linux OS चलाना है", "नेस्टेड वर्चुअलाइजेशन चाहिए"], comparison: "पूरी LXC बनाम KVM तुलना देखें" },
    comparison: { title: "LXC बनाम KVM", lead: "VPS Hosting (LXC) LXC प्रदान करता है। इसका अर्थ स्पष्ट रूप से समझें।", feature: "सुविधा", offer: "LXC (हमारी पेशकश)", chooseLxc: "इन स्थितियों में LXC चुनें…", chooseKvm: "इन स्थितियों में KVM चुनें…", lxcItems: ["मानक Linux workloads चलाते हैं", "कम मासिक लागत चाहते हैं", "तेज़ provisioning और reboot चाहते हैं", "होस्ट कर्नेल आपके लिए पर्याप्त है"], kvmItems: ["कस्टम या पुराना Linux कर्नेल चाहिए", "Windows Server या *BSD चाहिए", "नेस्टेड वर्चुअलाइजेशन चाहिए", "हार्डवेयर स्तर का isolation चाहिए"], plans: "LXC प्लान देखें" },
    distributions: { title: "उपलब्ध वितरण", lead: "अपने ऐप, पैकेज ecosystem और संचालन शैली के अनुसार Linux आधार चुनें।", deploy: "सर्वर deploy करें", release: "रिलीज़", variant: "वेरिएंट", alias: "उपनाम", source: "स्रोत", useCases: "उपयोग के मामले" },
  }, pa: {
    lxc: { title: "LXC ਸਮਝਾਇਆ ਗਿਆ", lead: "Linux ਕੰਟੇਨਰ ਸਰਵਰਾਂ ਦੀ ਸੰਖੇਪ ਅਤੇ ਸਪਸ਼ਟ ਜਾਣ-ਪਛਾਣ—ਉਹ ਕੀ ਹਨ, ਕੀ ਨਹੀਂ ਹਨ ਅਤੇ ਕਦੋਂ ਚੁਣਨੇ ਹਨ.", what: "LXC ਕੀ ਹੈ", whatBody: "LXC (Linux Containers) ਸਾਂਝੇ ਹੋਸਟ ਕਰਨਲ ਉੱਤੇ ਇੱਕ ਪੂਰਾ ਅਤੇ ਵੱਖਰਾ Linux userspace ਚਲਾਉਂਦਾ ਹੈ. ਸਰਵਰ ਦੇ ਅੰਦਰ ਇਹ ਆਮ Linux ਮਸ਼ੀਨ ਵਾਂਗ ਕੰਮ ਕਰਦਾ ਹੈ: systemd, apt ਜਾਂ dnf, cron, SSH, ufw ਅਤੇ Docker ਕੰਮ ਕਰਦੇ ਹਨ.", docker: "LXC ਅਤੇ Docker ਵਿੱਚ ਅੰਤਰ", dockerBody: "Docker ਕੰਟੇਨਰ ਇੱਕ ਪ੍ਰਕਿਰਿਆ ਨੂੰ ਪੈਕ ਕਰਦੇ ਹਨ, ਜਦਕਿ LXC ਕੰਟੇਨਰ ਪੂਰਾ ਓਪਰੇਟਿੰਗ ਸਿਸਟਮ ਚਲਾਉਂਦੇ ਹਨ. ਤੁਸੀਂ ਪੈਕੇਜ ਇੰਸਟਾਲ ਕਰ ਸਕਦੇ ਹੋ, ਕਈ ਸੇਵਾਵਾਂ ਚਲਾ ਸਕਦੇ ਹੋ ਅਤੇ ਸਥਿਤੀ ਬਣਾਈ ਰੱਖ ਸਕਦੇ ਹੋ.", kvm: "LXC ਅਤੇ KVM ਵਿੱਚ ਅੰਤਰ", kvmBody: "KVM ਪੂਰੇ ਹਾਰਡਵੇਅਰ ਅਤੇ ਹਰ ਗੈਸਟ ਕਰਨਲ ਦੀ ਨਕਲ ਕਰਦਾ ਹੈ. LXC ਹੋਸਟ ਕਰਨਲ ਸਾਂਝਾ ਕਰਦਾ ਹੈ, ਇਸ ਲਈ ਤੇਜ਼ ਅਤੇ ਕਿਫ਼ਾਇਤੀ ਹੈ, ਪਰ ਕਸਟਮ ਕਰਨਲ ਜਾਂ Windows ਨਹੀਂ ਚਲਾ ਸਕਦਾ.", choose: "LXC ਕਦੋਂ ਚੁਣਨਾ ਹੈ", chooseItems: ["ਵੈੱਬਸਾਈਟ, ਬਲੌਗ ਅਤੇ ਸਥਿਰ ਜਾਂ ਗਤੀਸ਼ੀਲ ਐਪ", "API ਅਤੇ ਮਾਈਕ੍ਰੋਸਰਵਿਸ", "Discord/Telegram ਬੌਟ ਅਤੇ cron ਕੰਮ", "ਡਿਵੈਲਪਮੈਂਟ ਅਤੇ staging ਵਾਤਾਵਰਣ", "Linux ਸਿੱਖਣਾ ਜਾਂ ਛੋਟਾ ਗੇਮ ਸਰਵਰ ਚਲਾਉਣਾ"], instead: "KVM ਕਦੋਂ ਚੁਣਨਾ ਹੈ", insteadItems: ["ਕਸਟਮ Linux ਕਰਨਲ ਜਾਂ ਕਰਨਲ ਮੌਡਿਊਲ ਚਾਹੀਦਾ ਹੈ", "Windows ਜਾਂ ਗ਼ੈਰ-Linux OS ਚਲਾਉਣਾ ਹੈ", "ਨੈਸਟਡ ਵਰਚੁਅਲਾਈਜ਼ੇਸ਼ਨ ਚਾਹੀਦੀ ਹੈ"], comparison: "ਪੂਰੀ LXC ਬਨਾਮ KVM ਤੁਲਨਾ ਵੇਖੋ" },
    comparison: { title: "LXC ਬਨਾਮ KVM", lead: "VPS Hosting (LXC) LXC ਪ੍ਰਦਾਨ ਕਰਦਾ ਹੈ. ਇਸਦਾ ਅਰਥ ਸਪਸ਼ਟ ਤੌਰ ਉੱਤੇ ਸਮਝੋ.", feature: "ਸੁਵਿਧਾ", offer: "LXC (ਸਾਡੀ ਪੇਸ਼ਕਸ਼)", chooseLxc: "ਇਨ੍ਹਾਂ ਸਥਿਤੀਆਂ ਵਿੱਚ LXC ਚੁਣੋ…", chooseKvm: "ਇਨ੍ਹਾਂ ਸਥਿਤੀਆਂ ਵਿੱਚ KVM ਚੁਣੋ…", lxcItems: ["ਮਿਆਰੀ Linux workloads ਚਲਾਉਂਦੇ ਹਨ", "ਘੱਟ ਮਹੀਨਾਵਾਰ ਲਾਗਤ ਚਾਹੁੰਦੇ ਹਨ", "ਤੇਜ਼ provisioning ਅਤੇ reboot ਚਾਹੁੰਦੇ ਹਨ", "ਹੋਸਟ ਕਰਨਲ ਤੁਹਾਡੇ ਲਈ ਕਾਫ਼ੀ ਹੈ"], kvmItems: ["ਕਸਟਮ ਜਾਂ ਪੁਰਾਣਾ Linux ਕਰਨਲ ਚਾਹੀਦਾ ਹੈ", "Windows Server ਜਾਂ *BSD ਚਾਹੀਦਾ ਹੈ", "ਨੈਸਟਡ ਵਰਚੁਅਲਾਈਜ਼ੇਸ਼ਨ ਚਾਹੀਦੀ ਹੈ", "ਹਾਰਡਵੇਅਰ ਪੱਧਰ ਦਾ isolation ਚਾਹੀਦਾ ਹੈ"], plans: "LXC ਪਲਾਨ ਵੇਖੋ" },
    distributions: { title: "ਉਪਲਬਧ ਡਿਸਟ੍ਰੀਬਿਊਸ਼ਨ", lead: "ਆਪਣੀ ਐਪ, ਪੈਕੇਜ ecosystem ਅਤੇ ਸੰਚਾਲਨ ਸ਼ੈਲੀ ਅਨੁਸਾਰ Linux ਆਧਾਰ ਚੁਣੋ.", deploy: "ਸਰਵਰ deploy ਕਰੋ", release: "ਰਿਲੀਜ਼", variant: "ਵੇਰੀਐਂਟ", alias: "ਉਪਨਾਮ", source: "ਸਰੋਤ", useCases: "ਵਰਤੋਂ ਦੇ ਮਾਮਲੇ" },
  }, gu: {
    lxc: { title: "LXC સમજાવ્યું", lead: "Linux કન્ટેનર સર્વરનો ટૂંકો અને સ્પષ્ટ પરિચય, તે શું છે, શું નથી અને ક્યારે પસંદ કરવું.", what: "LXC શું છે", whatBody: "LXC (Linux Containers) વહેંચાયેલા હોસ્ટ કર્નલ પર સંપૂર્ણ અને અલગ Linux userspace ચલાવે છે. સર્વરની અંદર તે સામાન્ય Linux મશીનની જેમ કામ કરે છે: systemd, apt અથવા dnf, cron, SSH, ufw અને Docker કામ કરે છે.", docker: "LXC અને Docker વચ્ચેનો તફાવત", dockerBody: "Docker કન્ટેનર એક પ્રક્રિયાને પૅક કરે છે, જ્યારે LXC કન્ટેનર આખી ઓપરેટિંગ સિસ્ટમ ચલાવે છે. તમે પૅકેજ ઇન્સ્ટોલ કરી શકો છો, ઘણી સેવાઓ ચલાવી શકો છો અને સ્થિતિ જાળવી શકો છો.", kvm: "LXC અને KVM વચ્ચેનો તફાવત", kvmBody: "KVM આખા હાર્ડવેર અને દરેક ગેસ્ટ કર્નલનું અનુકરણ કરે છે. LXC હોસ્ટ કર્નલ વહેંચે છે, તેથી ઝડપી અને સસ્તું છે, પરંતુ કસ્ટમ કર્નલ કે Windows ચલાવી શકતું નથી.", choose: "LXC ક્યારે પસંદ કરવું", chooseItems: ["વેબસાઇટ, બ્લોગ અને સ્થિર કે ગતિશીલ એપ", "API અને માઇક્રોસર્વિસ", "Discord/Telegram બૉટ અને cron કાર્યો", "ડેવલપમેન્ટ અને staging પરિવેશ", "Linux શીખવું અથવા નાનું ગેમ સર્વર ચલાવવું"], instead: "KVM ક્યારે પસંદ કરવું", insteadItems: ["કસ્ટમ Linux કર્નલ અથવા કર્નલ મૉડ્યુલ જોઈએ", "Windows અથવા Linux સિવાયની OS ચલાવવી છે", "નેસ્ટેડ વર્ચ્યુઅલાઇઝેશન જોઈએ"], comparison: "LXC વિરુદ્ધ KVM ની પૂરી સરખામણી જુઓ" },
    comparison: { title: "LXC વિરુદ્ધ KVM", lead: "VPS Hosting (LXC) LXC પ્રદાન કરે છે. તેનો અર્થ સ્પષ્ટ રીતે સમજો.", feature: "સુવિધા", offer: "LXC (અમારી ઓફર)", chooseLxc: "આ સ્થિતિઓમાં LXC પસંદ કરો…", chooseKvm: "આ સ્થિતિઓમાં KVM પસંદ કરો…", lxcItems: ["પ્રમાણભૂત Linux workloads ચલાવો છો", "ઓછો માસિક ખર્ચ જોઈએ છે", "ઝડપી provisioning અને reboot જોઈએ છે", "હોસ્ટ કર્નલ તમારા માટે પૂરતી છે"], kvmItems: ["કસ્ટમ અથવા જૂની Linux કર્નલ જોઈએ", "Windows Server અથવા *BSD જોઈએ", "નેસ્ટેડ વર્ચ્યુઅલાઇઝેશન જોઈએ", "હાર્ડવેર સ્તરનું isolation જોઈએ"], plans: "LXC પ્લાન જુઓ" },
    distributions: { title: "ઉપલબ્ધ ડિસ્ટ્રિબ્યુશન", lead: "તમારી એપ, પૅકેજ ecosystem અને સંચાલન શૈલી પ્રમાણે Linux આધાર પસંદ કરો.", deploy: "સર્વર deploy કરો", release: "રિલીઝ", variant: "વેરિઅન્ટ", alias: "ઉપનામ", source: "સ્રોત", useCases: "ઉપયોગના કિસ્સા" },
  }, mr: {
    lxc: { title: "LXC समजावून सांगितले", lead: "Linux कंटेनर सर्व्हरची संक्षिप्त आणि स्पष्ट ओळख — ते काय आहेत, काय नाहीत आणि कधी निवडावेत.", what: "LXC म्हणजे काय", whatBody: "LXC (Linux Containers) शेअर्ड होस्ट कर्नेलवर पूर्ण आणि वेगळे Linux userspace चालवतो. सर्व्हरच्या आत तो सामान्य Linux मशीनसारखा काम करतो: systemd, apt किंवा dnf, cron, SSH, ufw आणि Docker चालतात.", docker: "LXC आणि Docker मधील फरक", dockerBody: "Docker कंटेनर एक प्रक्रिया पॅक करतात, तर LXC कंटेनर संपूर्ण ऑपरेटिंग सिस्टम चालवतात. तुम्ही पॅकेज इन्स्टॉल करू शकता, अनेक सेवा चालवू शकता आणि स्थिती टिकवून ठेवू शकता.", kvm: "LXC आणि KVM मधील फरक", kvmBody: "KVM संपूर्ण हार्डवेअर आणि प्रत्येक गेस्ट कर्नेलचे अनुकरण करतो. LXC होस्ट कर्नेल शेअर करतो, म्हणून तो जलद आणि किफायतशीर आहे, पण कस्टम कर्नेल किंवा Windows चालवू शकत नाही.", choose: "LXC कधी निवडावा", chooseItems: ["वेबसाइट, ब्लॉग आणि स्थिर किंवा डायनॅमिक अॅप", "API आणि मायक्रोसर्व्हिस", "Discord/Telegram बॉट आणि cron कामे", "डेव्हलपमेंट आणि staging वातावरण", "Linux शिकणे किंवा लहान गेम सर्व्हर चालवणे"], instead: "KVM कधी निवडावा", insteadItems: ["कस्टम Linux कर्नेल किंवा कर्नेल मॉड्यूल हवे आहे", "Windows किंवा Linux नसलेली OS चालवायची आहे", "नेस्टेड व्हर्च्युअलायझेशन हवे आहे"], comparison: "पूर्ण LXC विरुद्ध KVM तुलना पहा" },
    comparison: { title: "LXC विरुद्ध KVM", lead: "VPS Hosting (LXC) LXC पुरवते. याचा अर्थ स्पष्टपणे समजून घ्या.", feature: "वैशिष्ट्य", offer: "LXC (आमची ऑफर)", chooseLxc: "या स्थितींमध्ये LXC निवडा…", chooseKvm: "या स्थितींमध्ये KVM निवडा…", lxcItems: ["मानक Linux workloads चालवता", "कमी मासिक खर्च हवा आहे", "जलद provisioning आणि reboot हवे आहे", "होस्ट कर्नेल तुमच्यासाठी पुरेसा आहे"], kvmItems: ["कस्टम किंवा जुना Linux कर्नेल हवा आहे", "Windows Server किंवा *BSD हवे आहे", "नेस्टेड व्हर्च्युअलायझेशन हवे आहे", "हार्डवेअर स्तरावरील isolation हवे आहे"], plans: "LXC प्लॅन पहा" },
    distributions: { title: "उपलब्ध डिस्ट्रिब्यूशन", lead: "तुमचे अॅप, पॅकेज ecosystem आणि कामकाजाच्या शैलीनुसार Linux आधार निवडा.", deploy: "सर्व्हर deploy करा", release: "रिलीज", variant: "व्हेरिएंट", alias: "उपनाव", source: "स्रोत", useCases: "वापराची प्रकरणे" },
  }, te: {
    lxc: { title: "LXC వివరణ", lead: "Linux కంటైనర్ సర్వర్‌ల సంక్షిప్త, స్పష్టమైన పరిచయం: అవి ఏమిటి, ఏవి కావు, ఎప్పుడు ఎంచుకోవాలి.", what: "LXC అంటే ఏమిటి", whatBody: "LXC (Linux Containers) పంచుకున్న హోస్ట్ కెర్నల్‌పై పూర్తి, వేరుచేసిన Linux userspaceను నడుపుతుంది. సర్వర్ లోపల ఇది సాధారణ Linux మెషీన్ లాగా పని చేస్తుంది: systemd, apt లేదా dnf, cron, SSH, ufw, Docker పని చేస్తాయి.", docker: "LXC, Docker మధ్య తేడా", dockerBody: "Docker కంటైనర్‌లు ఒక ప్రాసెస్‌ను ప్యాక్ చేస్తాయి, LXC కంటైనర్‌లు మొత్తం ఆపరేటింగ్ సిస్టమ్‌ను నడుపుతాయి. మీరు ప్యాకేజీలను ఇన్‌స్టాల్ చేయవచ్చు, అనేక సేవలను నడపవచ్చు, స్థితిని ఉంచుకోవచ్చు.", kvm: "LXC, KVM మధ్య తేడా", kvmBody: "KVM మొత్తం హార్డ్‌వేర్‌ను, ప్రతి గెస్ట్ కెర్నల్‌ను అనుకరిస్తుంది. LXC హోస్ట్ కెర్నల్‌ను పంచుకుంటుంది, కాబట్టి వేగంగా, చవకగా ఉంటుంది, కానీ కస్టమ్ కెర్నల్ లేదా Windows నడపలేదు.", choose: "LXC ఎప్పుడు ఎంచుకోవాలి", chooseItems: ["వెబ్‌సైట్‌లు, బ్లాగ్‌లు, స్థిర లేదా డైనమిక్ యాప్‌లు", "API, మైక్రోసర్వీస్‌లు", "Discord/Telegram బాట్‌లు, cron పనులు", "డెవలప్‌మెంట్, staging వాతావరణాలు", "Linux నేర్చుకోవడం లేదా చిన్న గేమ్ సర్వర్ నడపడం"], instead: "KVM ఎప్పుడు ఎంచుకోవాలి", insteadItems: ["కస్టమ్ Linux కెర్నల్ లేదా కెర్నల్ మాడ్యూల్స్ కావాలి", "Windows లేదా Linux కాని OS నడపాలి", "నెస్టెడ్ వర్చువలైజేషన్ కావాలి"], comparison: "పూర్తి LXC vs KVM పోలికను చూడండి" },
    comparison: { title: "LXC vs KVM", lead: "VPS Hosting (LXC) LXCని అందిస్తుంది. దీని అర్థాన్ని స్పష్టంగా తెలుసుకోండి.", feature: "ఫీచర్", offer: "LXC (మా ఆఫర్)", chooseLxc: "ఈ సందర్భాల్లో LXC ఎంచుకోండి…", chooseKvm: "ఈ సందర్భాల్లో KVM ఎంచుకోండి…", lxcItems: ["ప్రామాణిక Linux workloads నడుపుతారు", "తక్కువ నెలవారీ ఖర్చు కావాలి", "వేగవంతమైన provisioning, reboot కావాలి", "హోస్ట్ కెర్నల్ మీకు సరిపోతుంది"], kvmItems: ["కస్టమ్ లేదా పాత Linux కెర్నల్ కావాలి", "Windows Server లేదా *BSD కావాలి", "నెస్టెడ్ వర్చువలైజేషన్ కావాలి", "హార్డ్‌వేర్ స్థాయి isolation కావాలి"], plans: "LXC ప్లాన్‌లను చూడండి" },
    distributions: { title: "అందుబాటులో ఉన్న డిస్ట్రిబ్యూషన్‌లు", lead: "మీ యాప్, ప్యాకేజీ ecosystem, నిర్వహణ శైలికి తగిన Linux ఆధారాన్ని ఎంచుకోండి.", deploy: "సర్వర్‌ను deploy చేయండి", release: "రిలీజ్", variant: "వేరియంట్", alias: "ఇంటి పేరు", source: "మూలం", useCases: "ఉపయోగ సందర్భాలు" },
  }, ta: {
    lxc: { title: "LXC விளக்கம்", lead: "Linux கன்டெய்னர் சேவையகங்களுக்கு ஒரு சுருக்கமான, தெளிவான அறிமுகம்: அவை என்ன, என்ன அல்ல, எப்போது தேர்ந்தெடுக்கலாம்.", what: "LXC என்றால் என்ன", whatBody: "LXC (Linux Containers) பகிரப்பட்ட ஹோஸ்ட் கர்னலில் முழுமையான, தனிமைப்படுத்தப்பட்ட Linux userspace-ஐ இயக்குகிறது. சேவையகத்துக்குள் இது சாதாரண Linux கணினி போலச் செயல்படும்: systemd, apt அல்லது dnf, cron, SSH, ufw மற்றும் Docker வேலை செய்யும்.", docker: "LXC-க்கும் Docker-க்கும் உள்ள வேறுபாடு", dockerBody: "Docker கன்டெய்னர்கள் ஒரு செயல்முறையைத் தொகுக்கின்றன; LXC கன்டெய்னர்கள் முழு இயக்க முறைமையை இயக்குகின்றன. தொகுப்புகளை நிறுவலாம், பல சேவைகளை இயக்கலாம், நிலையைத் தக்கவைக்கலாம்.", kvm: "LXC-க்கும் KVM-க்கும் உள்ள வேறுபாடு", kvmBody: "KVM முழு வன்பொருளையும் ஒவ்வொரு விருந்தினர் கர்னலையும் உருவகப்படுத்துகிறது. LXC ஹோஸ்ட் கர்னலைப் பகிர்வதால் வேகமானதும் சிக்கனமானதுமாகும்; ஆனால் தனிப்பயன் கர்னல் அல்லது Windows-ஐ இயக்க முடியாது.", choose: "LXC-ஐ எப்போது தேர்ந்தெடுக்கலாம்", chooseItems: ["இணையதளங்கள், வலைப்பதிவுகள் மற்றும் நிலையான அல்லது இயங்குநிலைப் பயன்பாடுகள்", "API-களும் மைக்ரோசேவைகளும்", "Discord/Telegram போட்கள் மற்றும் cron பணிகள்", "மேம்பாடு மற்றும் staging சூழல்கள்", "Linux கற்றல் அல்லது சிறிய கேம் சேவையகத்தை இயக்குதல்"], instead: "KVM-ஐ எப்போது தேர்ந்தெடுக்கலாம்", insteadItems: ["தனிப்பயன் Linux கர்னல் அல்லது கர்னல் தொகுதிகள் தேவை", "Windows அல்லது Linux அல்லாத OS-ஐ இயக்க வேண்டும்", "உள்ளமை மெய்நிகராக்கம் தேவை"], comparison: "முழு LXC vs KVM ஒப்பீட்டைப் பாருங்கள்" },
    comparison: { title: "LXC vs KVM", lead: "VPS Hosting (LXC) LXC-ஐ வழங்குகிறது. இதன் பொருளைத் தெளிவாகப் புரிந்துகொள்ளுங்கள்.", feature: "அம்சம்", offer: "LXC (எங்கள் வழங்கல்)", chooseLxc: "இந்தச் சூழல்களில் LXC-ஐத் தேர்ந்தெடுங்கள்…", chooseKvm: "இந்தச் சூழல்களில் KVM-ஐத் தேர்ந்தெடுங்கள்…", lxcItems: ["நிலையான Linux workloads-ஐ இயக்குகிறீர்கள்", "குறைந்த மாதச் செலவு வேண்டும்", "வேகமான provisioning மற்றும் reboot வேண்டும்", "ஹோஸ்ட் கர்னல் உங்களுக்குப் போதுமானது"], kvmItems: ["தனிப்பயன் அல்லது பழைய Linux கர்னல் தேவை", "Windows Server அல்லது *BSD தேவை", "உள்ளமை மெய்நிகராக்கம் தேவை", "வன்பொருள் மட்டத்தில் isolation தேவை"], plans: "LXC திட்டங்களைப் பார்" },
    distributions: { title: "கிடைக்கும் விநியோகங்கள்", lead: "உங்கள் பயன்பாடு, தொகுப்புச் சூழல் மற்றும் செயல்பாட்டு முறைக்கு ஏற்ப Linux அடிப்படையைத் தேர்ந்தெடுங்கள்.", deploy: "சேவையகத்தை நிறுவு", release: "வெளியீடு", variant: "மாறுபாடு", alias: "மாற்றுப்பெயர்", source: "மூலம்", useCases: "பயன்பாட்டு நிகழ்வுகள்" },
  },
  bn: {
    lxc: { title: "LXC পরিচিতি", lead: "Linux কনটেইনার সার্ভার সম্পর্কে সংক্ষিপ্ত ও পরিষ্কার ধারণা—কী, কী নয় এবং কখন ব্যবহার করবেন।", what: "LXC কী", whatBody: "LXC (Linux Containers) একটি শেয়ার করা host kernel-এর ওপর সম্পূর্ণ বিচ্ছিন্ন Linux userspace চালায়। সার্ভারের ভিতরে এটি সাধারণ Linux মেশিনের মতো কাজ করে: systemd, apt বা dnf, cron, SSH, ufw এবং Docker চলে।", docker: "LXC ও Docker-এর পার্থক্য", dockerBody: "Docker কনটেইনার একটি প্রক্রিয়া ঘিরে রাখে; LXC কনটেইনার সম্পূর্ণ অপারেটিং সিস্টেম চালায়। প্যাকেজ ইনস্টল, একাধিক পরিষেবা ও স্থায়ী state রাখা যায়।", kvm: "LXC ও KVM-এর পার্থক্য", kvmBody: "KVM সম্পূর্ণ hardware stack এবং প্রতিটি guest kernel অনুকরণ করে। LXC host kernel ভাগ করে, তাই দ্রুত ও সাশ্রয়ী, কিন্তু custom kernel বা Windows চালাতে পারে না।", choose: "কখন LXC বেছে নেবেন", chooseItems: ["ওয়েবসাইট, ব্লগ ও static বা dynamic app", "API ও microservice", "Discord/Telegram bot ও cron worker", "Development ও staging environment", "Linux শেখা বা ছোট game server চালানো"], instead: "কখন KVM বেছে নেবেন", insteadItems: ["Custom Linux kernel বা kernel module দরকার", "Windows বা non-Linux OS চালাতে হবে", "Nested virtualization দরকার"], comparison: "সম্পূর্ণ LXC বনাম KVM তুলনা দেখুন" },
    comparison: { title: "LXC বনাম KVM", lead: "VPS Hosting (LXC) LXC দেয়। এর অর্থ পরিষ্কারভাবে দেখুন।", feature: "বৈশিষ্ট্য", offer: "LXC (আমাদের পরিষেবা)", chooseLxc: "এই ক্ষেত্রে LXC বেছে নিন…", chooseKvm: "এই ক্ষেত্রে KVM বেছে নিন…", lxcItems: ["Standard Linux workload চালান", "কম মাসিক খরচ চান", "দ্রুত provisioning ও reboot চান", "Host kernel আপনার জন্য যথেষ্ট"], kvmItems: ["Custom বা পুরোনো Linux kernel দরকার", "Windows Server বা *BSD দরকার", "Nested virtualization দরকার", "Hardware-level isolation দরকার"], plans: "LXC plan দেখুন" },
    distributions: { title: "উপলভ্য distribution", lead: "আপনার app, package ecosystem ও পরিচালনার অভ্যাসের সঙ্গে মেলে এমন Linux base বেছে নিন।", deploy: "Server deploy করুন", release: "Release", variant: "Variant", alias: "Alias", source: "Source", useCases: "ব্যবহারের ক্ষেত্র" },
  },
  id: {
    lxc: { title: "LXC dijelaskan", lead: "Penjelasan singkat dan jujur tentang server container Linux—apa itu, apa bukan, dan kapan harus memilihnya.", what: "Apa itu LXC", whatBody: "LXC (Linux Containers) menjalankan userspace Linux lengkap dan terisolasi di atas kernel host bersama. Dari dalam server, perilakunya seperti mesin Linux biasa: systemd, apt atau dnf, cron, SSH, ufw, dan Docker berfungsi.", docker: "Perbedaan LXC dan Docker", dockerBody: "Container Docker membungkus satu proses, sedangkan container LXC membungkus sistem operasi lengkap. Anda dapat memasang paket, menjalankan banyak layanan, dan mempertahankan state seperti VM kecil.", kvm: "Perbedaan LXC dan KVM", kvmBody: "KVM mengemulasikan seluruh hardware dan kernel untuk setiap guest. LXC berbagi kernel host sehingga lebih cepat dan hemat, tetapi tidak dapat menjalankan kernel khusus atau Windows.", choose: "Kapan memilih LXC", chooseItems: ["Situs web, blog, dan aplikasi statis atau dinamis", "API dan microservice", "Bot Discord/Telegram dan worker cron", "Lingkungan development dan staging", "Belajar Linux atau menjalankan server game kecil"], instead: "Kapan memilih KVM", insteadItems: ["Membutuhkan kernel Linux khusus atau modul kernel", "Harus menjalankan Windows atau OS non-Linux", "Membutuhkan nested virtualization"], comparison: "Lihat perbandingan LXC dan KVM" },
    comparison: { title: "LXC vs KVM", lead: "VPS Hosting (LXC) menawarkan LXC. Berikut arti pilihan ini.", feature: "Fitur", offer: "LXC (yang kami tawarkan)", chooseLxc: "Pilih LXC jika…", chooseKvm: "Pilih KVM jika…", lxcItems: ["Menjalankan workload Linux standar", "Menginginkan biaya bulanan rendah", "Menginginkan provisioning dan reboot cepat", "Kernel host sudah sesuai"], kvmItems: ["Membutuhkan kernel Linux khusus atau lama", "Membutuhkan Windows Server atau *BSD", "Membutuhkan nested virtualization", "Membutuhkan isolasi tingkat hardware"], plans: "Lihat paket LXC" },
    distributions: { title: "Distribusi yang tersedia", lead: "Pilih basis Linux yang sesuai dengan aplikasi, ekosistem paket, dan kebiasaan operasional Anda.", deploy: "Deploy server", release: "Rilis", variant: "Varian", alias: "Alias", source: "Sumber", useCases: "Kasus penggunaan" },
  },
  ja: {
    lxc: { title: "LXC の説明", lead: "Linux コンテナサーバーを簡潔に説明します。できること、できないこと、選ぶべき場面を紹介します。", what: "LXC とは", whatBody: "LXC（Linux Containers）は共有ホストカーネル上で完全に分離された Linux userspace を実行します。サーバー内では通常の Linux マシンと同じように systemd、apt または dnf、cron、SSH、ufw、Docker を利用できます。", docker: "LXC と Docker の違い", dockerBody: "Docker コンテナは単一プロセスを包みますが、LXC コンテナは完全な OS を包みます。パッケージをインストールし、複数のサービスを実行し、状態を保持できます。", kvm: "LXC と KVM の違い", kvmBody: "KVM はハードウェア全体とゲストごとのカーネルをエミュレートします。LXC はホストカーネルを共有するため高速で低コストですが、カスタムカーネルや Windows は実行できません。", choose: "LXC を選ぶ場面", chooseItems: ["Web サイト、ブログ、静的または動的アプリ", "API とマイクロサービス", "Discord/Telegram ボットと cron ワーカー", "開発・ステージング環境", "Linux の学習や小規模ゲームサーバー"], instead: "KVM を選ぶ場面", insteadItems: ["カスタム Linux カーネルまたはカーネルモジュールが必要", "Windows または Linux 以外の OS が必要", "ネストされた仮想化が必要"], comparison: "LXC と KVM の詳しい比較を見る" },
    comparison: { title: "LXC と KVM", lead: "VPS Hosting (LXC) は LXC を提供しています。この選択の意味を説明します。", feature: "機能", offer: "LXC（提供サービス）", chooseLxc: "LXC を選ぶ場合…", chooseKvm: "KVM を選ぶ場合…", lxcItems: ["標準的な Linux ワークロードを実行する", "月額コストを抑えたい", "高速なプロビジョニングと再起動が必要", "ホストカーネルで問題ない"], kvmItems: ["カスタムまたは古い Linux カーネルが必要", "Windows Server または *BSD が必要", "ネストされた仮想化が必要", "ハードウェアレベルの分離が必要"], plans: "LXC プランを見る" },
    distributions: { title: "利用できるディストリビューション", lead: "アプリ、パッケージエコシステム、運用方法に合う Linux ベースを選択してください。", deploy: "サーバーをデプロイ", release: "リリース", variant: "バリアント", alias: "エイリアス", source: "ソース", useCases: "用途" },
  },
  ru: {
    lxc: { title: "LXC: объяснение", lead: "Кратко и честно о Linux-контейнерах: что это такое, чем они не являются и когда их выбирать.", what: "Что такое LXC", whatBody: "LXC (Linux Containers) запускает полноценное изолированное пользовательское пространство Linux поверх общего ядра хоста. Внутри сервер выглядит как обычный Linux: работают systemd, apt или dnf, cron, SSH, ufw и Docker.", docker: "Чем LXC отличается от Docker", dockerBody: "Docker-контейнеры оборачивают один процесс, а LXC-контейнеры — полноценную операционную систему. Можно устанавливать пакеты, запускать несколько сервисов и сохранять состояние.", kvm: "Чем LXC отличается от KVM", kvmBody: "KVM эмулирует всё оборудование и отдельное ядро для каждой гостевой системы. LXC использует ядро хоста, поэтому быстрее и дешевле, но не поддерживает пользовательское ядро или Windows.", choose: "Когда выбирать LXC", chooseItems: ["Сайты, блоги и статические или динамические приложения", "API и микросервисы", "Боты Discord/Telegram и cron-задачи", "Среды разработки и staging", "Изучение Linux или небольшой игровой сервер"], instead: "Когда выбирать KVM", insteadItems: ["Нужно собственное ядро Linux или модули ядра", "Нужно запускать Windows или не-Linux ОС", "Нужна вложенная виртуализация"], comparison: "Полное сравнение LXC и KVM" },
    comparison: { title: "LXC или KVM", lead: "VPS Hosting (LXC) предлагает LXC. Вот что означает этот выбор.", feature: "Возможность", offer: "LXC (наша услуга)", chooseLxc: "Выбирайте LXC, если…", chooseKvm: "Выбирайте KVM, если…", lxcItems: ["Запускаете стандартные Linux-нагрузки", "Нужна низкая ежемесячная стоимость", "Нужны быстрое создание и перезапуск", "Ядро хоста подходит"], kvmItems: ["Нужно собственное или старое ядро Linux", "Нужны Windows Server или *BSD", "Нужна вложенная виртуализация", "Нужна изоляция на уровне оборудования"], plans: "Посмотреть тарифы LXC" },
    distributions: { title: "Доступные дистрибутивы", lead: "Выберите базу Linux под приложение, экосистему пакетов и привычный процесс эксплуатации.", deploy: "Развернуть сервер", release: "Релиз", variant: "Вариант", alias: "Псевдоним", source: "Источник", useCases: "Варианты использования" },
  },
  it: {
    lxc: { title: "LXC spiegato", lead: "Una panoramica breve e chiara dei server container Linux: cosa sono, cosa non sono e quando sceglierli.", what: "Cos’è LXC", whatBody: "LXC (Linux Containers) esegue uno userspace Linux completo e isolato sopra un kernel host condiviso. Dal server funziona come una macchina Linux normale: systemd, apt o dnf, cron, SSH, ufw e Docker sono disponibili.", docker: "Differenze tra LXC e Docker", dockerBody: "I container Docker racchiudono un singolo processo; i container LXC racchiudono un sistema operativo completo. Puoi installare pacchetti, eseguire più servizi e conservare lo stato.", kvm: "Differenze tra LXC e KVM", kvmBody: "KVM emula tutto l’hardware e un kernel per ogni guest. LXC condivide il kernel host, quindi è più veloce ed economico, ma non può eseguire un kernel personalizzato o Windows.", choose: "Quando scegliere LXC", chooseItems: ["Siti web, blog e app statiche o dinamiche", "API e microservizi", "Bot Discord/Telegram e job cron", "Ambienti di sviluppo e staging", "Imparare Linux o eseguire un piccolo game server"], instead: "Quando scegliere KVM", insteadItems: ["Serve un kernel Linux personalizzato o moduli del kernel", "Devi eseguire Windows o un OS non Linux", "Serve la virtualizzazione annidata"], comparison: "Vedi il confronto completo tra LXC e KVM" },
    comparison: { title: "LXC o KVM", lead: "VPS Hosting (LXC) offre LXC. Ecco cosa comporta questa scelta.", feature: "Funzionalità", offer: "LXC (la nostra offerta)", chooseLxc: "Scegli LXC quando…", chooseKvm: "Scegli KVM quando…", lxcItems: ["Esegui workload Linux standard", "Vuoi un costo mensile contenuto", "Vuoi provisioning e riavvii rapidi", "Il kernel host è sufficiente"], kvmItems: ["Ti serve un kernel Linux personalizzato o precedente", "Ti servono Windows Server o *BSD", "Ti serve la virtualizzazione annidata", "Ti serve isolamento a livello hardware"], plans: "Vedi i piani LXC" },
    distributions: { title: "Distribuzioni disponibili", lead: "Scegli la base Linux adatta all’app, all’ecosistema dei pacchetti e alle tue abitudini operative.", deploy: "Distribuisci il server", release: "Release", variant: "Variante", alias: "Alias", source: "Sorgente", useCases: "Casi d’uso" },
  },
  ko: {
    lxc: { title: "LXC 설명", lead: "Linux 컨테이너 서버를 간단하고 정확하게 설명합니다. 무엇인지, 무엇이 아닌지, 언제 선택할지 알아보세요.", what: "LXC란", whatBody: "LXC(Linux Containers)는 공유 호스트 커널 위에서 완전히 격리된 Linux userspace를 실행합니다. 서버 안에서는 일반 Linux 머신처럼 systemd, apt 또는 dnf, cron, SSH, ufw, Docker를 사용할 수 있습니다.", docker: "LXC와 Docker의 차이", dockerBody: "Docker 컨테이너는 단일 프로세스를 감싸지만 LXC 컨테이너는 전체 운영체제를 감쌉니다. 패키지 설치, 여러 서비스 실행, 상태 유지가 가능합니다.", kvm: "LXC와 KVM의 차이", kvmBody: "KVM은 전체 하드웨어와 게스트별 커널을 에뮬레이트합니다. LXC는 호스트 커널을 공유하므로 빠르고 저렴하지만 사용자 지정 커널이나 Windows를 실행할 수 없습니다.", choose: "LXC를 선택할 때", chooseItems: ["웹사이트, 블로그, 정적 또는 동적 앱", "API와 마이크로서비스", "Discord/Telegram 봇과 cron 작업", "개발 및 staging 환경", "Linux 학습 또는 소규모 게임 서버"], instead: "KVM을 선택할 때", insteadItems: ["사용자 지정 Linux 커널 또는 커널 모듈이 필요함", "Windows 또는 Linux가 아닌 OS를 실행해야 함", "중첩 가상화가 필요함"], comparison: "LXC와 KVM 전체 비교 보기" },
    comparison: { title: "LXC와 KVM", lead: "VPS Hosting (LXC)는 LXC를 제공합니다. 이 선택의 의미를 투명하게 설명합니다.", feature: "기능", offer: "LXC(제공 서비스)", chooseLxc: "다음과 같다면 LXC…", chooseKvm: "다음과 같다면 KVM…", lxcItems: ["표준 Linux 워크로드를 실행함", "낮은 월 비용을 원함", "빠른 프로비저닝과 재시작이 필요함", "호스트 커널로 충분함"], kvmItems: ["사용자 지정 또는 오래된 Linux 커널이 필요함", "Windows Server 또는 *BSD가 필요함", "중첩 가상화가 필요함", "하드웨어 수준의 격리가 필요함"], plans: "LXC 요금제 보기" },
    distributions: { title: "사용 가능한 배포판", lead: "앱, 패키지 생태계 및 운영 방식에 맞는 Linux 기반을 선택하세요.", deploy: "서버 배포", release: "릴리스", variant: "변형", alias: "별칭", source: "소스", useCases: "사용 사례" },
  },
  tr: {
    lxc: { title: "LXC açıklaması", lead: "Linux container sunucularına kısa ve dürüst bir bakış: nedir, ne değildir ve ne zaman seçilmelidir.", what: "LXC nedir", whatBody: "LXC (Linux Containers), paylaşılan bir host kernel üzerinde tam ve yalıtılmış bir Linux userspace çalıştırır. Sunucunun içinden normal bir Linux makinesi gibi görünür: systemd, apt veya dnf, cron, SSH, ufw ve Docker çalışır.", docker: "LXC ve Docker arasındaki fark", dockerBody: "Docker container tek bir süreci sarar; LXC container tam bir işletim sistemini sarar. Paket kurabilir, birden fazla hizmet çalıştırabilir ve durumu koruyabilirsiniz.", kvm: "LXC ve KVM arasındaki fark", kvmBody: "KVM tüm donanımı ve her konuk için bir kernel’i emüle eder. LXC host kernel’i paylaşır; bu nedenle daha hızlı ve ekonomiktir, ancak özel kernel veya Windows çalıştıramaz.", choose: "LXC ne zaman seçilmeli", chooseItems: ["Web siteleri, bloglar ve statik veya dinamik uygulamalar", "API’ler ve mikro hizmetler", "Discord/Telegram botları ve cron işleri", "Geliştirme ve staging ortamları", "Linux öğrenmek veya küçük oyun sunucusu çalıştırmak"], instead: "KVM ne zaman seçilmeli", insteadItems: ["Özel Linux kernel’i veya kernel modülleri gerekir", "Windows veya Linux dışı işletim sistemi çalıştırılmalıdır", "İç içe sanallaştırma gerekir"], comparison: "LXC ve KVM karşılaştırmasını gör" },
    comparison: { title: "LXC ve KVM", lead: "VPS Hosting (LXC) LXC sunar. Bu seçimin ne anlama geldiğini açıkça anlatıyoruz.", feature: "Özellik", offer: "LXC (sunduğumuz)", chooseLxc: "Şu durumda LXC…", chooseKvm: "Şu durumda KVM…", lxcItems: ["Standart Linux iş yükleri çalıştırıyorsanız", "Düşük aylık maliyet istiyorsanız", "Hızlı hazırlama ve yeniden başlatma istiyorsanız", "Host kernel sizin için uygunsa"], kvmItems: ["Özel veya eski Linux kernel’i gerekiyorsa", "Windows Server veya *BSD gerekiyorsa", "İç içe sanallaştırma gerekiyorsa", "Donanım düzeyinde yalıtım gerekiyorsa"], plans: "LXC planlarını gör" },
    distributions: { title: "Kullanılabilir dağıtımlar", lead: "Uygulamanıza, paket ekosisteminize ve işletim alışkanlıklarınıza uygun Linux temelini seçin.", deploy: "Sunucu dağıt", release: "Sürüm", variant: "Varyant", alias: "Takma ad", source: "Kaynak", useCases: "Kullanım alanları" },
  },
  vi: {
    lxc: { title: "Giải thích về LXC", lead: "Tổng quan ngắn gọn và rõ ràng về máy chủ container Linux: chúng là gì, không phải gì và khi nào nên chọn.", what: "LXC là gì", whatBody: "LXC (Linux Containers) chạy một userspace Linux đầy đủ và cô lập trên kernel máy chủ dùng chung. Bên trong, nó hoạt động như một máy Linux thông thường: systemd, apt hoặc dnf, cron, SSH, ufw và Docker đều hoạt động.", docker: "LXC khác Docker như thế nào", dockerBody: "Container Docker bao bọc một tiến trình, còn container LXC bao bọc toàn bộ hệ điều hành. Bạn có thể cài gói, chạy nhiều dịch vụ và giữ trạng thái như một VM nhỏ.", kvm: "LXC khác KVM như thế nào", kvmBody: "KVM mô phỏng toàn bộ phần cứng và kernel riêng cho từng guest. LXC dùng chung kernel máy chủ nên nhanh và tiết kiệm hơn, nhưng không chạy được kernel tùy chỉnh hoặc Windows.", choose: "Khi nào nên chọn LXC", chooseItems: ["Website, blog và ứng dụng tĩnh hoặc động", "API và microservice", "Bot Discord/Telegram và tác vụ cron", "Môi trường phát triển và staging", "Học Linux hoặc chạy máy chủ game nhỏ"], instead: "Khi nào nên chọn KVM", insteadItems: ["Cần kernel Linux tùy chỉnh hoặc module kernel", "Cần chạy Windows hoặc hệ điều hành không phải Linux", "Cần ảo hóa lồng nhau"], comparison: "Xem so sánh đầy đủ giữa LXC và KVM" },
    comparison: { title: "LXC và KVM", lead: "VPS Hosting (LXC) cung cấp LXC. Đây là ý nghĩa của lựa chọn đó.", feature: "Tính năng", offer: "LXC (dịch vụ chúng tôi cung cấp)", chooseLxc: "Chọn LXC khi…", chooseKvm: "Chọn KVM khi…", lxcItems: ["Chạy workload Linux tiêu chuẩn", "Muốn chi phí hàng tháng thấp", "Muốn cấp phát và khởi động lại nhanh", "Kernel máy chủ đáp ứng nhu cầu"], kvmItems: ["Cần kernel Linux tùy chỉnh hoặc cũ", "Cần Windows Server hoặc *BSD", "Cần ảo hóa lồng nhau", "Cần cách ly ở cấp phần cứng"], plans: "Xem các gói LXC" },
    distributions: { title: "Các bản phân phối khả dụng", lead: "Chọn nền tảng Linux phù hợp với ứng dụng, hệ sinh thái gói và thói quen vận hành của bạn.", deploy: "Triển khai máy chủ", release: "Bản phát hành", variant: "Biến thể", alias: "Bí danh", source: "Nguồn", useCases: "Trường hợp sử dụng" },
  },
  nl: {
    lxc: { title: "LXC uitgelegd", lead: "Een korte, duidelijke uitleg van Linux-containerservers: wat ze zijn, wat ze niet zijn en wanneer je ze kiest.", what: "Wat is LXC", whatBody: "LXC (Linux Containers) voert een volledige, geïsoleerde Linux-userspace uit op een gedeelde hostkernel. Binnen de server werkt alles als op een gewone Linux-machine: systemd, apt of dnf, cron, SSH, ufw en Docker.", docker: "Verschil tussen LXC en Docker", dockerBody: "Docker-containers verpakken één proces; LXC-containers verpakken een volledig besturingssysteem. Je kunt pakketten installeren, meerdere services draaien en status bewaren.", kvm: "Verschil tussen LXC en KVM", kvmBody: "KVM emuleert de volledige hardware en een kernel per gast. LXC deelt de hostkernel, waardoor het sneller en goedkoper is, maar een aangepaste kernel of Windows niet kan draaien.", choose: "Wanneer kies je LXC", chooseItems: ["Websites, blogs en statische of dynamische apps", "API’s en microservices", "Discord/Telegram-bots en cron-workers", "Development- en stagingomgevingen", "Linux leren of een kleine gameserver draaien"], instead: "Wanneer kies je KVM", insteadItems: ["Je hebt een aangepaste Linux-kernel of kernelmodules nodig", "Je moet Windows of een niet-Linux-besturingssysteem draaien", "Je hebt geneste virtualisatie nodig"], comparison: "Bekijk de volledige vergelijking tussen LXC en KVM" },
    comparison: { title: "LXC versus KVM", lead: "VPS Hosting (LXC) biedt LXC. Dit is wat die keuze betekent.", feature: "Functie", offer: "LXC (ons aanbod)", chooseLxc: "Kies LXC wanneer…", chooseKvm: "Kies KVM wanneer…", lxcItems: ["Je standaard Linux-workloads draait", "Je lage maandelijkse kosten wilt", "Je snel provisionen en herstarten wilt", "De hostkernel geschikt is"], kvmItems: ["Je een aangepaste of oude Linux-kernel nodig hebt", "Je Windows Server of *BSD nodig hebt", "Je geneste virtualisatie nodig hebt", "Je isolatie op hardwareniveau nodig hebt"], plans: "Bekijk LXC-plannen" },
    distributions: { title: "Beschikbare distributies", lead: "Kies de Linux-basis die past bij je app, pakkete­cosysteem en manier van werken.", deploy: "Server implementeren", release: "Release", variant: "Variant", alias: "Alias", source: "Bron", useCases: "Gebruikssituaties" },
  },
  pl: {
    lxc: { title: "LXC wyjaśnione", lead: "Krótkie i jasne omówienie serwerów kontenerowych Linux: czym są, czym nie są i kiedy je wybrać.", what: "Czym jest LXC", whatBody: "LXC (Linux Containers) uruchamia pełną, odizolowaną przestrzeń użytkownika Linux na współdzielonym jądrze hosta. W środku działa jak zwykły Linux: systemd, apt lub dnf, cron, SSH, ufw i Docker są dostępne.", docker: "Czym LXC różni się od Dockera", dockerBody: "Kontenery Dockera opakowują pojedynczy proces, a kontenery LXC cały system operacyjny. Możesz instalować pakiety, uruchamiać wiele usług i zachowywać stan.", kvm: "Czym LXC różni się od KVM", kvmBody: "KVM emuluje cały sprzęt i osobne jądro dla każdego gościa. LXC współdzieli jądro hosta, więc jest szybszy i tańszy, ale nie obsługuje własnego jądra ani Windows.", choose: "Kiedy wybrać LXC", chooseItems: ["Strony, blogi i aplikacje statyczne lub dynamiczne", "API i mikrousługi", "Boty Discord/Telegram i zadania cron", "Środowiska deweloperskie i stagingowe", "Nauka Linuxa lub mały serwer gry"], instead: "Kiedy wybrać KVM", insteadItems: ["Potrzebujesz własnego jądra Linux lub modułów jądra", "Musisz uruchomić Windows lub system inny niż Linux", "Potrzebujesz zagnieżdżonej wirtualizacji"], comparison: "Zobacz pełne porównanie LXC i KVM" },
    comparison: { title: "LXC czy KVM", lead: "VPS Hosting (LXC) oferuje LXC. Wyjaśniamy, co oznacza ten wybór.", feature: "Funkcja", offer: "LXC (nasza oferta)", chooseLxc: "Wybierz LXC, gdy…", chooseKvm: "Wybierz KVM, gdy…", lxcItems: ["Uruchamiasz standardowe obciążenia Linux", "Chcesz niskiego kosztu miesięcznego", "Potrzebujesz szybkiego uruchamiania i restartów", "Jądro hosta jest wystarczające"], kvmItems: ["Potrzebujesz własnego lub starszego jądra Linux", "Potrzebujesz Windows Server lub *BSD", "Potrzebujesz zagnieżdżonej wirtualizacji", "Potrzebujesz izolacji sprzętowej"], plans: "Zobacz plany LXC" },
    distributions: { title: "Dostępne dystrybucje", lead: "Wybierz bazę Linux pasującą do aplikacji, ekosystemu pakietów i sposobu pracy.", deploy: "Wdróż serwer", release: "Wydanie", variant: "Wariant", alias: "Alias", source: "Źródło", useCases: "Przypadki użycia" },
  },
};

export function lxcPublicCopy(locale: string): PublicCopy {
  const code = normalizeLocale(locale) || "en";
  return COMPLETE_LXC_PUBLIC[code] || COMPLETE_LXC_PUBLIC.en;
}

export function currentPublicCopy() {
  const code = locale();
  return { locale: code, copy: lxcPublicCopy(code) };
}
