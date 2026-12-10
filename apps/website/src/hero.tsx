import { useEffect, useState } from "react"
import { HugeiconsIcon } from "@hugeicons/react"
import {
  ArrowRight01Icon,
  ArrowUp02Icon,
  CubeIcon,
  InboxIcon,
  Search01Icon,
  Target01Icon,
  UserIcon,
  ZapIcon,
} from "@hugeicons/core-free-icons"
import type { IconSvgElement } from "@hugeicons/react"
import { Button } from "@/components/ui/button"
import { Kbd } from "@/components/ui/kbd"
import { IssueIcon, StatusMark } from "@/components/issues/issue-controls"
import { ForgeLogo } from "@/components/forge-logo"
import { cn } from "@/lib/utils"
import { heroIssues, statuses } from "./data"
import {
  APP_URL,
  AgentAvatar,
  IssueRow,
  container,
  darkButton,
  lightButton,
} from "./ui"

const nav: Array<{ label: string; icon: IconSvgElement; count?: number }> = [
  { label: "Inbox", icon: InboxIcon, count: 3 },
  { label: "My issues", icon: UserIcon },
  { label: "Ask Forge", icon: ZapIcon },
  { label: "Projects", icon: CubeIcon },
  { label: "Initiatives", icon: Target01Icon },
]

const groups = [
  { status: "in-review", name: "In Review" },
  { status: "in-progress", name: "In Progress" },
  { status: "todo", name: "Todo" },
  { status: "done", name: "Done" },
  { status: "backlog", name: "Backlog" },
]

const integrations = [
  { name: "GitHub", src: "/img/integrations/gh.svg" },
  { name: "Claude", src: "/img/integrations/claude.svg" },
  { name: "OpenAI Codex", src: "/img/integrations/openai.svg" },
  { name: "Google Meet", src: "/img/integrations/google-meet.svg" },
  { name: "Microsoft Teams", src: "/img/integrations/microsoft-teams.svg" },
  { name: "Zoom", src: "/img/integrations/zoom.svg" },
]

export function Hero() {
  const [settled, setSettled] = useState(false)
  useEffect(() => {
    const id = requestAnimationFrame(() => setSettled(true))
    return () => cancelAnimationFrame(id)
  }, [])

  return (
    <section className="relative overflow-hidden pt-40 md:pt-56">
      <div className={container}>
        <h1 className="max-w-[640px] text-[40px] leading-[1.06] font-semibold tracking-[-0.03em] text-balance md:text-[52px]">
          Where people and agents ship software together
        </h1>
        <div className="mt-10 flex flex-wrap items-center gap-3">
          <Button
            className={lightButton}
            render={<a href={`${APP_URL}/signup`} />}
            nativeButton={false}
          >
            Start building
          </Button>
          <Button
            className={darkButton}
            render={<a href="#issues" />}
            nativeButton={false}
          >
            Take the tour
          </Button>
          <a
            href="#agents"
            className="group ml-auto hidden h-9 items-center gap-2 rounded-full border border-white/[0.1] pr-3 pl-1 text-[14px] text-[#8a8f98] transition-colors hover:text-foreground md:inline-flex"
          >
            <span className="rounded-full bg-white/[0.08] px-2 py-0.5 text-[12px] text-foreground">
              New
            </span>
            Agents open pull requests
            <HugeiconsIcon
              icon={ArrowRight01Icon}
              className="size-3.5 transition-transform group-hover:translate-x-0.5"
            />
          </a>
        </div>
      </div>

      <div className="relative mx-auto mt-20 w-full max-w-[1344px] px-4 md:mt-24">
        <div
          data-settled={settled}
          className="hero-tilt relative rounded-[22px] border border-white/[0.06] bg-white/[0.015] p-2"
        >
          <div className="app-frame overflow-hidden rounded-[14px] bg-[#0b0c0d]">
            <AppWindow />
          </div>
          <AskForgePanel />
        </div>
        <div
          aria-hidden="true"
          className="pointer-events-none absolute inset-x-0 bottom-0 h-64 bg-gradient-to-b from-transparent to-[#08090a]"
        />
      </div>

      <div className={cn(container, "pt-20 pb-6")}>
        <p className="font-mono text-[12px] tracking-[0.04em] text-[#8a8f98] uppercase">
          Works with the tools you already use
        </p>
        <ul className="mt-10 flex flex-wrap items-center gap-x-10 gap-y-6 lg:justify-between lg:gap-x-8">
          {integrations.map((item) => (
            <li
              key={item.name}
              className="flex shrink-0 items-center gap-2 text-[17px] font-medium tracking-tight whitespace-nowrap text-foreground/80"
            >
              <img
                src={item.src}
                alt=""
                className="size-6 object-contain brightness-0 invert"
              />
              {item.name}
            </li>
          ))}
        </ul>
      </div>
    </section>
  )
}

function AppWindow() {
  return (
    <div className="flex h-[540px] text-left md:h-[760px]" aria-hidden="true">
      <aside className="hidden w-[244px] shrink-0 flex-col gap-0.5 border-r border-white/[0.06] bg-[#0d0e0f] p-3 md:flex">
        <div className="mb-4 flex items-center gap-2 px-1.5 pt-1 text-[13px] font-medium">
          <span className="flex size-5 items-center justify-center rounded-md bg-[#5e6ad2]">
            <ForgeLogo variant="icon" inverted className="size-3" />
          </span>
          Forge
          <span className="ml-auto flex gap-1 text-muted-foreground">
            <HugeiconsIcon icon={Search01Icon} className="size-3.5" />
          </span>
        </div>
        {nav.map((item, index) => (
          <div
            key={item.label}
            className={cn(
              "flex h-7 items-center gap-2 rounded-md px-2 text-[13px] text-muted-foreground",
              index === 1 && "bg-white/[0.05] text-foreground"
            )}
          >
            <HugeiconsIcon icon={item.icon} strokeWidth={1.7} className="size-4" />
            {item.label}
            {item.count && (
              <span className="ml-auto text-[11px] tabular-nums">{item.count}</span>
            )}
          </div>
        ))}
        <p className="mt-5 mb-1 px-2 text-[11px] font-medium text-muted-foreground/70">
          Your teams
        </p>
        {["Engineering", "Design", "Operations"].map((team, index) => (
          <div
            key={team}
            className="flex h-7 items-center gap-2 rounded-md px-2 text-[13px] text-muted-foreground"
          >
            <span
              className="size-4 rounded-[5px]"
              style={{ background: ["#5e6ad2", "#bb87fc", "#4cb782"][index] }}
            />
            {team}
          </div>
        ))}
        <div className="mt-auto flex items-center gap-2 rounded-lg border border-white/[0.06] p-2 text-[12px] text-muted-foreground">
          <IssueIcon name="spark" className="text-[#8a8fff]" />
          Ask Forge anything
          <Kbd className="ml-auto">⌘J</Kbd>
        </div>
      </aside>

      <div className="flex min-w-0 flex-1 flex-col">
        <div className="flex h-12 items-center gap-2 border-b border-white/[0.06] px-4 text-[13px]">
          <span className="font-medium">Engineering</span>
          <span className="text-muted-foreground">›</span>
          <span className="text-muted-foreground">Active issues</span>
          <div className="ml-auto flex items-center gap-1.5 text-muted-foreground">
            <span className="hidden h-6 items-center gap-1 rounded-full border border-white/[0.08] px-2 text-[12px] sm:inline-flex">
              <IssueIcon name="filter" /> Filter
            </span>
            <span className="inline-flex h-6 items-center gap-1 rounded-full border border-white/[0.08] px-2 text-[12px]">
              <IssueIcon name="settings" /> Display
            </span>
          </div>
        </div>
        <div className="min-h-0 flex-1 overflow-hidden">
          {groups.map((group) => {
            const issues = heroIssues.filter((issue) => issue.status === group.status)
            if (!issues.length) return null
            return (
              <div key={group.status}>
                <div className="flex h-9 items-center gap-2 bg-white/[0.025] px-4 text-[13px]">
                  <StatusMark id={group.status} statuses={statuses} />
                  <span className="font-medium">{group.name}</span>
                  <span className="text-muted-foreground tabular-nums">
                    {issues.length}
                  </span>
                  <IssueIcon name="add" className="ml-auto text-muted-foreground" />
                </div>
                {issues.map((issue) => (
                  <IssueRow key={issue.key} issue={issue} />
                ))}
              </div>
            )
          })}
        </div>
      </div>
    </div>
  )
}

/** The agent chat that opens over any page, floated over the preview's lower right. */
function AskForgePanel() {
  return (
    <div
      aria-hidden="true"
      className="absolute right-6 bottom-28 hidden w-[440px] overflow-hidden rounded-2xl border border-white/[0.1] bg-[#121314]/95 text-left shadow-[0_40px_80px_-20px_rgb(0_0_0/0.9)] backdrop-blur-xl lg:block xl:-right-6"
    >
      <div className="flex h-11 items-center gap-2 border-b border-white/[0.06] px-4 text-[13px]">
        <AgentAvatar className="size-5" />
        <span className="font-medium">Ask Forge</span>
        <span className="text-muted-foreground">on FOR-128</span>
        <Kbd className="ml-auto">esc</Kbd>
      </div>
      <div className="flex flex-col gap-3 p-4 text-[13px]">
        <p className="ml-auto max-w-[80%] rounded-xl rounded-br-sm bg-white/[0.06] px-3 py-2">
          Why does the cycle badge still show last cycle?
        </p>
        <div className="flex flex-col gap-1.5 text-muted-foreground">
          <p className="flex items-center gap-2">
            <IssueIcon name="search" /> Read issue-cycle-badge.tsx
          </p>
          <p className="flex items-center gap-2">
            <IssueIcon name="branch" /> Drafted a fix on agent/for-128
          </p>
        </div>
        <p className="leading-relaxed text-foreground/90">
          The badge caches the cycle at mount, so rollover never reaches it. I
          drafted a patch and need your approval to open the pull request.
        </p>
      </div>
      <div className="m-3 mt-0 flex items-center gap-2 rounded-xl border border-white/[0.08] bg-black/20 px-3 py-2.5 text-[13px] text-muted-foreground">
        Ask a follow-up…
        <span className="ml-auto flex size-6 items-center justify-center rounded-full bg-[#5e6ad2] text-white">
          <HugeiconsIcon icon={ArrowUp02Icon} className="size-3.5" />
        </span>
      </div>
    </div>
  )
}
