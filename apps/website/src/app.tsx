import { useEffect, useState } from "react"
import { Button } from "@/components/ui/button"
import { cn } from "@/lib/utils"
import { Hero } from "./hero"
import {
  AgentsSection,
  IssuesSection,
  KnowledgeSection,
  PlanningSection,
  PlatformSection,
} from "./sections"
import { APP_URL, Reveal, Wordmark, container, darkButton, lightButton } from "./ui"

const links = [
  { href: "#issues", label: "Issues" },
  { href: "#planning", label: "Planning" },
  { href: "#agents", label: "Agents" },
  { href: "#knowledge", label: "Docs and calls" },
]

export function App() {
  return (
    <>
      <a
        href="#main"
        className="sr-only focus:not-sr-only focus:fixed focus:top-3 focus:left-3 focus:z-50 focus:rounded-md focus:bg-background focus:px-3 focus:py-2"
      >
        Skip to content
      </a>
      <Header />
      <main id="main" tabIndex={-1} className="outline-none">
        <Hero />
        <IssuesSection />
        <PlanningSection />
        <AgentsSection />
        <KnowledgeSection />
        <PlatformSection />
        <Closing />
      </main>
      <Footer />
    </>
  )
}

function Header() {
  const [scrolled, setScrolled] = useState(false)
  useEffect(() => {
    const onScroll = () => setScrolled(window.scrollY > 8)
    onScroll()
    window.addEventListener("scroll", onScroll, { passive: true })
    return () => window.removeEventListener("scroll", onScroll)
  }, [])

  return (
    <header
      className={cn(
        "fixed inset-x-0 top-0 z-40 border-b transition-colors duration-300",
        scrolled
          ? "border-white/[0.08] bg-[#08090a]/80 backdrop-blur-xl"
          : "border-white/[0.06] bg-[#08090a]"
      )}
    >
      <nav aria-label="Main" className={cn(container, "flex h-[72px] items-center gap-6")}>
        <a href="/" aria-label="Forge home">
          <Wordmark />
        </a>
        <ul className="ml-auto hidden items-center gap-6 text-[14px] text-[#8a8f98] md:flex">
          {links.map((link) => (
            <li key={link.href}>
              <a className="transition-colors hover:text-foreground" href={link.href}>
                {link.label}
              </a>
            </li>
          ))}
        </ul>
        <span aria-hidden="true" className="hidden h-4 w-px bg-white/[0.12] md:block" />
        <div className="ml-auto flex items-center gap-3 md:ml-0">
          <a
            href={`${APP_URL}/login`}
            className="text-[14px] text-[#8a8f98] transition-colors hover:text-foreground"
          >
            Log in
          </a>
          <Button
            size="sm"
            className={cn(lightButton, "h-8 px-3 text-[14px]")}
            render={<a href={`${APP_URL}/signup`} />}
            nativeButton={false}
          >
            Sign up
          </Button>
        </div>
      </nav>
    </header>
  )
}

function Closing() {
  return (
    <section className="py-40 md:py-56">
      <Reveal className={cn(container, "flex flex-col items-center text-center")}>
        <h2 className="text-[40px] leading-[1.06] font-semibold tracking-[-0.03em] md:text-[64px]">
          Built for your team.
          <br />
          Ready for your agents.
        </h2>
        <div className="mt-10 flex flex-wrap justify-center gap-3">
          <Button
            className={lightButton}
            render={<a href={`${APP_URL}/signup`} />}
            nativeButton={false}
          >
            Start building
          </Button>
          <Button
            className={darkButton}
            render={<a href={`${APP_URL}/download`} />}
            nativeButton={false}
          >
            Download for macOS
          </Button>
        </div>
      </Reveal>
    </section>
  )
}

const footer = [
  { title: "Product", links },
  {
    title: "App",
    links: [
      { href: `${APP_URL}/download`, label: "macOS app" },
      { href: `${APP_URL}/settings/api`, label: "Public API" },
    ],
  },
  {
    title: "Account",
    links: [
      { href: `${APP_URL}/login`, label: "Log in" },
      { href: `${APP_URL}/signup`, label: "Sign up" },
    ],
  },
]

function Footer() {
  return (
    <footer className="border-t border-white/[0.06]">
      <div className={cn(container, "grid gap-12 py-16 text-[14px] md:grid-cols-[2fr_1fr_1fr_1fr]")}>
        <a href="/" aria-label="Forge home" className="self-start">
          <Wordmark />
        </a>
        {footer.map((column) => (
          <div key={column.title} className="flex flex-col gap-3">
            <p className="font-medium">{column.title}</p>
            {column.links.map((link) => (
              <a
                key={link.href}
                href={link.href}
                className="text-[#8a8f98] transition-colors hover:text-foreground"
              >
                {link.label}
              </a>
            ))}
          </div>
        ))}
      </div>
      <div className={cn(container, "pb-12 text-[13px] text-[#8a8f98]/70")}>
        © {new Date().getFullYear()} Forge
      </div>
    </footer>
  )
}
