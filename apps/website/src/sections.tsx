import { useState } from "react"
import { HugeiconsIcon } from "@hugeicons/react"
import {
  ApiIcon,
  Calendar03Icon,
  CallIcon,
  Cancel01Icon,
  CheckmarkCircle02Icon,
  ComputerIcon,
  File01Icon,
  RepeatIcon,
} from "@hugeicons/core-free-icons"
import type { IconSvgElement } from "@hugeicons/react"
import { AgentApprovalCard } from "@/components/agent/agent-approval-card"
import { AgentArtifactCard } from "@/components/agent/agent-artifact-card"
import { AssigneeMark, IssueIcon, StatusMark } from "@/components/issues/issue-controls"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { MilestoneMark } from "@/components/ui/milestone-mark"
import { Progress } from "@/components/ui/progress"
import { Switch } from "@/components/ui/switch"
import { cn } from "@/lib/utils"
import {
  approvalEvent,
  artifactEvent,
  inbox,
  loops,
  milestones,
  projects,
  recurring,
  statuses,
  transcript,
  triageIssues,
} from "./data"
import {
  APP_URL,
  AgentAvatar,
  Card,
  CardGrid,
  IssueRow,
  Reveal,
  Section,
  Window,
  container,
} from "./ui"

export function IssuesSection() {
  const [decided, setDecided] = useState<Record<string, "accepted" | "declined">>({})
  return (
    <Section
      id="issues"
      title="Triage everything in one queue."
      subtitle="Priorities, SLAs, and owners from the first minute."
    >
      <CardGrid className="lg:grid-cols-3">
        <Card
          title="Triage"
          href={`${APP_URL}/inbox`}
          visual={
            <Window
              className="w-full max-w-[400px]"
              title={
                <>
                  <IssueIcon name="layers" className="text-muted-foreground" />
                  Triage
                  <Badge variant="secondary" className="ml-1 h-4 px-1.5 text-[10px]">
                    {triageIssues.length - Object.keys(decided).length}
                  </Badge>
                </>
              }
            >
              {triageIssues.map((issue) => {
                const decision = decided[issue.key]
                return (
                  <div
                    key={issue.key}
                    className={cn(
                      "border-b border-white/[0.04] transition-opacity last:border-b-0",
                      decision && "opacity-40"
                    )}
                  >
                    <IssueRow issue={issue} showLabels={false} />
                    <div className="flex items-center gap-2 px-3 pb-3 text-[12px] text-muted-foreground">
                      {decision ? (
                        <span className="flex h-6 items-center gap-1.5">
                          <HugeiconsIcon
                            icon={decision === "accepted" ? CheckmarkCircle02Icon : Cancel01Icon}
                            className="size-3.5"
                          />
                          {decision === "accepted" ? "Moved to Todo" : "Declined"}
                        </span>
                      ) : (
                        <>
                          <Button
                            size="xs"
                            variant="outline"
                            onClick={() => setDecided((d) => ({ ...d, [issue.key]: "accepted" }))}
                          >
                            Accept
                          </Button>
                          <Button
                            size="xs"
                            variant="ghost"
                            onClick={() => setDecided((d) => ({ ...d, [issue.key]: "declined" }))}
                          >
                            Decline
                          </Button>
                        </>
                      )}
                    </div>
                  </div>
                )
              })}
            </Window>
          }
        >
          Bugs, support threads, and call follow-ups land in one place.
        </Card>
        <Card
          title="SLAs"
          href={`${APP_URL}/my-issues`}
          visual={
            <Window className="w-full max-w-[360px]" title="FOR-131 · Checkout returns 500">
              <dl className="grid grid-cols-[84px_1fr] gap-y-3 p-4 text-[13px] text-muted-foreground">
                <dt>Status</dt>
                <dd className="flex items-center gap-2 text-foreground">
                  <StatusMark id="in-progress" statuses={statuses} /> In Progress
                </dd>
                <dt>Priority</dt>
                <dd className="flex items-center gap-2 text-foreground">
                  <IssueIcon name="urgent" className="text-orange-400" /> Urgent
                </dd>
                <dt>Assignee</dt>
                <dd className="flex items-center gap-2 text-foreground">
                  <AssigneeMark name="Sam Ortiz" /> Sam Ortiz
                </dd>
                <dt>SLA</dt>
                <dd className="text-red-400">Breaches in 1h 52m</dd>
              </dl>
            </Window>
          }
        >
          Breach timers sit on the issue, so the queue shows what needs you first.
        </Card>
        <Card
          title="Recurring issues"
          href={`${APP_URL}/my-issues`}
          visual={
            <div className="flex w-full max-w-[340px] flex-col gap-2 text-left text-[13px]">
              <p className="mb-1 flex items-center gap-2 text-muted-foreground">
                <HugeiconsIcon icon={RepeatIcon} className="size-4" />
                Every Monday
              </p>
              {recurring.map((item, index) => (
                <div
                  key={item.key}
                  className={cn(
                    "flex items-center gap-2.5 rounded-lg border border-white/[0.06] bg-[#0f1011] px-3 py-2.5",
                    index > 0 && "opacity-60"
                  )}
                >
                  <StatusMark id={item.status} statuses={statuses} />
                  <span className="hidden font-mono text-[11.5px] text-muted-foreground sm:inline">{item.key}</span>
                  <span className="truncate">{item.title}</span>
                  <span className="ml-auto shrink-0 text-[12px] text-muted-foreground">{item.when}</span>
                </div>
              ))}
            </div>
          }
        >
          One canonical issue for each occurrence, never a pile of copies.
        </Card>
      </CardGrid>
    </Section>
  )
}

export function PlanningSection() {
  return (
    <Section
      id="planning"
      title="Plan in cycles. Steer with projects."
      subtitle="Unfinished work rolls forward on its own."
    >
      <CardGrid className="lg:grid-cols-[3fr_2fr]">
        <Card
          title="Cycles"
          href={`${APP_URL}/my-issues`}
          visual={
            <Window
              className="w-full max-w-[560px]"
              title={
                <>
                  <HugeiconsIcon icon={RepeatIcon} className="size-4 text-muted-foreground" />
                  Cycle 24
                  <span className="font-normal text-muted-foreground">Dec 8 – Dec 19</span>
                </>
              }
            >
              <div className="flex flex-col gap-5 p-4">
                <Progress value={64} className="[&_[data-slot=progress-indicator]]:bg-[#5e6ad2]" />
                <div className="grid grid-cols-3 gap-3 text-[12px]">
                  {[
                    { id: "todo", label: "Scope", value: "34" },
                    { id: "in-progress", label: "Started", value: "9" },
                    { id: "done", label: "Completed", value: "22" },
                  ].map((item) => (
                    <div key={item.id} className="rounded-lg border border-white/[0.06] p-3">
                      <p className="flex items-center gap-1.5 text-muted-foreground">
                        <StatusMark id={item.id} statuses={statuses} />
                        {item.label}
                      </p>
                      <p className="mt-1.5 text-xl font-medium tabular-nums">{item.value}</p>
                    </div>
                  ))}
                </div>
                <div className="rounded-lg border border-dashed border-white/[0.1] p-3 text-[12.5px] leading-relaxed text-muted-foreground">
                  <span className="text-foreground">3 issues</span> carry over to Cycle 25
                  when this cycle closes. Nothing is duplicated.
                </div>
              </div>
            </Window>
          }
        >
          A steady rhythm for the team, with automatic rollover at the end of each cycle.
        </Card>
        <Card
          title="Projects and milestones"
          href={`${APP_URL}/projects`}
          visual={
            <div className="flex w-full max-w-[380px] flex-col gap-1 text-left text-[13px]">
              {projects.map((project) => (
                <div
                  key={project.name}
                  className="flex items-center gap-2.5 rounded-lg px-2 py-2 hover:bg-white/[0.03]"
                >
                  <IssueIcon name="project" className="text-[#8a8fff]" />
                  <span className="truncate">{project.name}</span>
                  <span
                    className="ml-auto inline-flex h-5 shrink-0 items-center gap-1.5 rounded-full px-2 text-[11px]"
                    style={{ color: project.statusColor, background: `${project.statusColor}18` }}
                  >
                    {project.status}
                  </span>
                  <span className="w-9 text-right text-muted-foreground tabular-nums">
                    {project.progress}%
                  </span>
                </div>
              ))}
              <div className="mt-3 ml-4 flex flex-col gap-2.5 border-l border-white/[0.08] pl-4">
                {milestones.map((milestone) => (
                  <div key={milestone.name} className="flex items-center gap-2.5">
                    <MilestoneMark active={!milestone.done} />
                    <span className={cn(milestone.done && "text-muted-foreground")}>
                      {milestone.name}
                    </span>
                  </div>
                ))}
              </div>
            </div>
          }
        >
          See where every bet stands, from initiative down to milestone.
        </Card>
      </CardGrid>
    </Section>
  )
}

export function AgentsSection() {
  const [enabled, setEnabled] = useState<Record<string, boolean>>({
    [loops[0].name]: true,
    [loops[1].name]: true,
    [loops[2].name]: false,
  })
  return (
    <Section
      id="agents"
      title="Agents that work like teammates."
      subtitle="They investigate, patch, and ask before they act."
    >
      <CardGrid className="lg:grid-cols-[3fr_2fr]">
        <Card
          title="Forge Agent"
          href={`${APP_URL}/agent`}
          visualClassName="min-h-[380px]"
          visual={
            <Window
              className="w-full max-w-[560px]"
              title={
                <>
                  <AgentAvatar className="size-5" />
                  Forge Agent
                  <span className="font-normal text-muted-foreground">on FOR-128</span>
                </>
              }
            >
              <div className="flex flex-col gap-3 p-4 text-[13px]">
                <div className="flex flex-col gap-1.5 text-muted-foreground">
                  {[
                    "Read 4 files in src/components/issues",
                    "Found the stale cycle lookup in issue-cycle-badge.tsx",
                    "Ran 18 tests · all passing",
                  ].map((step) => (
                    <p key={step} className="flex items-center gap-2">
                      <HugeiconsIcon icon={CheckmarkCircle02Icon} className="size-3.5 text-[#4cb782]" />
                      {step}
                    </p>
                  ))}
                </div>
                <AgentArtifactCard event={artifactEvent} />
                <AgentApprovalCard event={approvalEvent} onResolve={async () => {}} />
              </div>
            </Window>
          }
        >
          Assign an issue and Forge writes the patch. Every write waits for your approval.
        </Card>
        <Card
          title="Loops"
          href={`${APP_URL}/agent`}
          visualClassName="min-h-[380px]"
          visual={
            <div className="flex w-full max-w-[360px] flex-col gap-2 text-left">
              {loops.map((loop) => (
                <div
                  key={loop.name}
                  className="flex items-center gap-3 rounded-xl border border-white/[0.06] bg-[#0f1011] px-4 py-3.5"
                >
                  <div className="min-w-0">
                    <p className="truncate text-[13px]">{loop.name}</p>
                    <p className="mt-0.5 flex items-center gap-1.5 text-[12px] text-muted-foreground">
                      <HugeiconsIcon icon={Calendar03Icon} className="size-3" />
                      {loop.schedule}
                    </p>
                  </div>
                  <Switch
                    className="ml-auto"
                    aria-label={`Run ${loop.name}`}
                    checked={enabled[loop.name]}
                    onCheckedChange={(value) => setEnabled((e) => ({ ...e, [loop.name]: value }))}
                  />
                </div>
              ))}
            </div>
          }
        >
          Triage sweeps, reminders, and summaries that run on your schedule.
        </Card>
      </CardGrid>
    </Section>
  )
}

export function KnowledgeSection() {
  return (
    <Section
      id="knowledge"
      title="Context lives next to the work."
      subtitle="Docs, notifications, and calls stay linked to their issues."
    >
      <CardGrid className="lg:grid-cols-3">
        <Card
          title="Inbox"
          href={`${APP_URL}/inbox`}
          visual={
            <Window className="w-full max-w-[380px]">
              {inbox.map((item) => (
                <div
                  key={item.what}
                  className="flex items-start gap-2.5 border-b border-white/[0.04] px-3 py-3 text-[13px] last:border-b-0"
                >
                  {item.who === "Forge Agent" ? (
                    <AgentAvatar className="mt-0.5" />
                  ) : (
                    <span className="mt-0.5">
                      <AssigneeMark name={item.who} />
                    </span>
                  )}
                  <p className="min-w-0 flex-1 leading-snug">
                    <span className="font-medium">{item.who}</span>{" "}
                    <span className="text-muted-foreground">{item.what}</span>
                  </p>
                  <span className="flex shrink-0 items-center gap-1.5 text-[11px] text-muted-foreground">
                    {item.when}
                    {item.unread && <span className="size-1.5 rounded-full bg-[#5e6ad2]" />}
                  </span>
                </div>
              ))}
            </Window>
          }
        >
          Mentions, reviews, and agent results, grouped by issue.
        </Card>
        <Card
          title="Documents"
          href={`${APP_URL}/my-issues`}
          visual={
            <Window
              className="w-full max-w-[360px]"
              title={
                <>
                  <HugeiconsIcon icon={File01Icon} className="size-4 text-muted-foreground" />
                  macOS app spec
                </>
              }
            >
              <div className="flex flex-col gap-3 p-4 text-[13px] leading-relaxed">
                <h3 className="text-base font-semibold tracking-tight">Native title bar</h3>
                <p className="text-muted-foreground">
                  Window chrome follows macOS conventions in full screen and split view.
                </p>
                <div className="flex items-center gap-2 rounded-lg border border-white/[0.06] bg-white/[0.02] px-2.5 py-2">
                  <StatusMark id="todo" statuses={statuses} />
                  <span className="font-mono text-[11.5px] text-muted-foreground">FOR-121</span>
                  <span className="truncate">Native title bar in full screen</span>
                </div>
              </div>
            </Window>
          }
        >
          Specs and notes with live issue links inside them.
        </Card>
        <Card
          title="Calls"
          href={`${APP_URL}/my-issues`}
          visual={
            <Window
              className="w-full max-w-[380px]"
              title={
                <>
                  <HugeiconsIcon icon={CallIcon} className="size-4 text-muted-foreground" />
                  Cycle 24 planning
                </>
              }
            >
              <div className="flex flex-col gap-3.5 p-4 text-[13px]">
                {transcript.map((line) => (
                  <div key={line.at} className="flex gap-2.5">
                    <span className="mt-0.5">
                      <AssigneeMark name={line.who} />
                    </span>
                    <div>
                      <p className="text-[12px] text-muted-foreground">
                        <span className="text-foreground">{line.who}</span> · {line.at}
                      </p>
                      <p className="mt-0.5 leading-relaxed text-foreground/85">{line.text}</p>
                    </div>
                  </div>
                ))}
              </div>
            </Window>
          }
        >
          Searchable transcripts, with follow-ups ready to file as issues.
        </Card>
      </CardGrid>
    </Section>
  )
}

const platform: Array<{ icon: IconSvgElement; title: string; body: string; href: string; link: string }> = [
  {
    icon: ApiIcon,
    title: "Public API",
    body: "A versioned HTTP API for teams, issues, and projects, with scoped keys that expire.",
    href: `${APP_URL}/settings/api`,
    link: "Create a key",
  },
  {
    icon: CallIcon,
    title: "Call imports",
    body: "Bring transcripts in from Google Meet, Microsoft Teams, and Zoom.",
    href: `${APP_URL}/settings/calls-and-transcripts`,
    link: "Connect calls",
  },
  {
    icon: ComputerIcon,
    title: "macOS app",
    body: "The same Forge on your desktop, with a native window and local agent runs.",
    href: `${APP_URL}/download`,
    link: "Download",
  },
]

export function PlatformSection() {
  return (
    <section className="pt-36 pb-12 md:pt-48">
      <Reveal className={container}>
        <h2 className="text-[26px] leading-[1.25] font-semibold tracking-[-0.022em] md:text-[32px]">
          Fits the way you already work
        </h2>
        <div className="mt-16 grid gap-12 md:grid-cols-3">
          {platform.map((item) => (
            <div key={item.title} className="flex flex-col gap-3">
              <HugeiconsIcon icon={item.icon} className="size-5 text-[#8a8f98]" />
              <p className="text-[15px] font-medium">{item.title}</p>
              <p className="max-w-[340px] text-[15px] leading-relaxed text-[#8a8f98]">
                {item.body}
              </p>
              <a
                href={item.href}
                className="mt-2 text-[15px] text-foreground transition-colors hover:text-[#a9aefc]"
              >
                {item.link} →
              </a>
            </div>
          ))}
        </div>
      </Reveal>
    </section>
  )
}
