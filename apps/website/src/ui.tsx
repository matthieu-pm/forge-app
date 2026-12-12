import { useEffect, useRef, useState } from "react"
import type { ReactNode } from "react"
import { HugeiconsIcon } from "@hugeicons/react"
import { ArrowRight02Icon } from "@hugeicons/core-free-icons"
import {
  AssigneeMark,
  IssueIcon,
  PriorityMark,
  StatusMark,
} from "@/components/issues/issue-controls"
import { ForgeLogo } from "@/components/forge-logo"
import { cn } from "@/lib/utils"
import { statuses } from "./data"
import type { SampleIssue } from "./data"

export const APP_URL = "https://app.forgenow.tech"

/** Text column width; card grids sit 32px wider on each side. */
export const container = "mx-auto w-full max-w-[1344px] px-6 md:px-8"
export const wideContainer = "mx-auto w-full max-w-[1376px] px-4"

/** Overrides the app's primary ring so the marketing call to action reads as a plain light pill. */
export const lightButton =
  "h-10 border-transparent bg-[#e6e6e6] px-4 text-[15px] text-[#08090a] shadow-none hover:border-transparent hover:bg-white"
export const darkButton =
  "h-10 border-white/[0.08] bg-white/[0.04] px-4 text-[15px] text-foreground shadow-none hover:bg-white/[0.08]"

export function Wordmark() {
  return (
    <span className="flex items-center gap-2 text-[18px] font-semibold tracking-tight">
      <ForgeLogo variant="mark" className="size-6" />
      Forge
    </span>
  )
}

/** Marks an element visible once it scrolls into view, for the fade-up reveal. */
export function useReveal<T extends HTMLElement>() {
  const ref = useRef<T>(null)
  const [visible, setVisible] = useState(false)
  useEffect(() => {
    const node = ref.current
    if (!node) return
    const observer = new IntersectionObserver(
      ([entry]) => {
        if (entry.isIntersecting) {
          setVisible(true)
          observer.disconnect()
        }
      },
      { threshold: 0.1 }
    )
    observer.observe(node)
    return () => observer.disconnect()
  }, [])
  return { ref, visible }
}

export function Reveal({
  children,
  className,
  delay = 0,
}: {
  children: ReactNode
  className?: string
  delay?: number
}) {
  const { ref, visible } = useReveal<HTMLDivElement>()
  return (
    <div
      ref={ref}
      data-visible={visible}
      className={cn("reveal", className)}
      style={{ transitionDelay: `${delay}ms` }}
    >
      {children}
    </div>
  )
}

export function Section({
  id,
  title,
  subtitle,
  children,
  className,
}: {
  id?: string
  title: string
  subtitle: string
  children: ReactNode
  className?: string
}) {
  return (
    <section
      id={id}
      className={cn("scroll-mt-20 pt-36 pb-12 md:pt-48", className)}
    >
      <Reveal className={container}>
        <h2 className="max-w-[760px] text-[26px] leading-[1.25] font-semibold tracking-[-0.022em] text-balance md:text-[32px]">
          <span className="text-foreground">{title}</span>
          <br />
          <span className="text-[#8a8f98]">{subtitle}</span>
        </h2>
      </Reveal>
      <Reveal className={cn(wideContainer, "mt-12 md:mt-16")} delay={80}>
        {children}
      </Reveal>
    </section>
  )
}

/** Bordered grid whose cells share hairline dividers, like one sheet cut into panes. */
export function CardGrid({
  children,
  className,
}: {
  children: ReactNode
  className?: string
}) {
  return (
    <div
      className={cn(
        "grid overflow-hidden rounded-[10px] border border-white/[0.08] bg-white/[0.08] gap-px",
        className
      )}
    >
      {children}
    </div>
  )
}

export function Card({
  title,
  children,
  visual,
  badge,
  href,
  className,
  visualClassName,
}: {
  title: string
  children: ReactNode
  visual: ReactNode
  badge?: string
  href?: string
  className?: string
  visualClassName?: string
}) {
  return (
    <article
      className={cn(
        "group relative flex min-h-[440px] flex-col bg-[#08090a]",
        className
      )}
    >
      {badge && (
        <span className="absolute top-7 left-7 z-10 rounded-[4px] bg-[#5e6ad2]/20 px-1.5 py-0.5 text-[11px] text-[#a9aefc]">
          {badge}
        </span>
      )}
      <div
        className={cn(
          "relative flex min-h-[300px] flex-1 items-center justify-center overflow-hidden px-8 pt-10",
          visualClassName
        )}
      >
        {visual}
        <div className="pointer-events-none absolute inset-x-0 bottom-0 h-10 bg-gradient-to-b from-transparent to-[#08090a]" />
      </div>
      <div className="flex items-end gap-6 px-8 pt-2 pb-8">
        <p className="max-w-[360px] text-[17px] leading-[1.6] text-[#8a8f98]">
          <span className="font-medium text-foreground">{title}.</span>{" "}
          {children}
        </p>
        {href && (
          <a
            href={href}
            aria-label={title}
            className="ml-auto flex size-10 shrink-0 items-center justify-center rounded-full border border-white/[0.1] text-foreground transition-colors group-hover:bg-white/[0.06]"
          >
            <HugeiconsIcon icon={ArrowRight02Icon} className="size-4" />
          </a>
        )}
      </div>
    </article>
  )
}

/** A floating window used inside card visuals. */
export function Window({
  children,
  className,
  title,
  actions,
}: {
  children: ReactNode
  className?: string
  title?: ReactNode
  actions?: ReactNode
}) {
  return (
    <div
      className={cn(
        "overflow-hidden rounded-xl border border-white/[0.08] bg-[#0f1011] text-left shadow-[0_24px_60px_-30px_rgb(0_0_0/0.9)]",
        className
      )}
    >
      {title && (
        <div className="flex h-10 items-center gap-2 border-b border-white/[0.06] px-3 text-[13px] font-medium">
          {title}
          <div className="ml-auto flex items-center gap-1 text-muted-foreground">
            {actions}
          </div>
        </div>
      )}
      {children}
    </div>
  )
}

export function LabelPill({ name, color }: { name: string; color: string }) {
  return (
    <span className="inline-flex h-5 items-center gap-1.5 rounded-full border border-white/[0.08] px-2 text-[11px] text-muted-foreground">
      <span className="size-1.5 rounded-full" style={{ background: color }} />
      {name}
    </span>
  )
}

export function IssueRow({
  issue,
  dense = false,
  showLabels = true,
}: {
  issue: SampleIssue
  dense?: boolean
  showLabels?: boolean
}) {
  return (
    <div
      className={cn(
        "group flex items-center gap-2.5 border-b border-white/[0.04] px-3 text-[13px] transition-colors last:border-b-0 hover:bg-white/[0.03]",
        dense ? "h-9" : "h-10"
      )}
    >
      <span className="flex w-4 justify-center text-muted-foreground">
        <PriorityMark priority={issue.priority} />
      </span>
      <span className="w-16 shrink-0 font-mono text-[11.5px] text-muted-foreground tabular-nums">
        {issue.key}
      </span>
      <StatusMark id={issue.status} statuses={statuses} />
      <span className="min-w-0 truncate text-foreground/90">{issue.title}</span>
      <span className="ml-auto hidden shrink-0 items-center gap-1.5 sm:flex">
        {issue.due && (
          <span className="inline-flex h-5 items-center gap-1 rounded-full bg-red-500/10 px-2 text-[11px] text-red-400">
            <IssueIcon name="clock" className="size-3" />
            {issue.due}
          </span>
        )}
        {showLabels &&
          issue.labels?.map((item) => <LabelPill key={item.name} {...item} />)}
      </span>
      <span className="flex w-5 shrink-0 justify-center text-muted-foreground">
        {issue.agent ? <AgentAvatar /> : <AssigneeMark name={issue.assignee} />}
      </span>
    </div>
  )
}

export function AgentAvatar({ className }: { className?: string }) {
  return (
    <span
      aria-hidden="true"
      className={cn(
        "inline-flex size-4 items-center justify-center rounded-full bg-[#5e6ad2]",
        className
      )}
    >
      <img src="/img/forge-app-icon-white.svg" alt="" className="size-2.5" />
    </span>
  )
}
