import type { AgentEvent } from "@/application/agents/event-contract"
import { initialTeamStatuses } from "@/lib/team-statuses"

/** The app's default workflow, so status marks render exactly as in Forge. */
export const statuses = initialTeamStatuses().statuses

export type SampleIssue = {
  key: string
  title: string
  status: string
  priority: "Urgent" | "High" | "Medium" | "Low" | "No priority"
  assignee?: string
  labels?: Array<{ name: string; color: string }>
  agent?: boolean
  due?: string
}

const label = {
  bug: { name: "Bug", color: "#eb5757" },
  feature: { name: "Feature", color: "#bb87fc" },
  agent: { name: "Agent", color: "#4ea7fc" },
  desktop: { name: "Desktop", color: "#4cb782" },
}

export const heroIssues: Array<SampleIssue> = [
  {
    key: "FOR-128",
    title: "Agent drafts a fix for the stale cycle badge",
    status: "in-review",
    priority: "High",
    assignee: "Forge Agent",
    labels: [label.agent, label.bug],
    agent: true,
  },
  {
    key: "FOR-126",
    title: "Carry unfinished work into the next cycle",
    status: "in-progress",
    priority: "Urgent",
    assignee: "Maya Chen",
    labels: [label.feature],
  },
  {
    key: "FOR-124",
    title: "Summarize Tuesday's design review into issues",
    status: "in-progress",
    priority: "Medium",
    assignee: "Forge Agent",
    labels: [label.agent],
    agent: true,
  },
  {
    key: "FOR-121",
    title: "Native title bar on macOS full screen",
    status: "todo",
    priority: "Medium",
    assignee: "Leo Park",
    labels: [label.desktop],
  },
  {
    key: "FOR-119",
    title: "One canonical issue for each recurring occurrence",
    status: "done",
    priority: "High",
    assignee: "Sam Ortiz",
    labels: [label.feature],
  },
  {
    key: "FOR-117",
    title: "Shared inbox groups notifications by issue",
    status: "done",
    priority: "Low",
    assignee: "Maya Chen",
  },
  {
    key: "FOR-115",
    title: "Explain SLA breaches in the triage queue",
    status: "todo",
    priority: "No priority",
    labels: [label.feature],
  },
  {
    key: "FOR-112",
    title: "Import labels and views from another tracker",
    status: "backlog",
    priority: "Low",
    assignee: "Leo Park",
  },
]

export const triageIssues: Array<SampleIssue> = [
  {
    key: "FOR-131",
    title: "Checkout returns 500 in EU",
    status: "backlog",
    priority: "Urgent",
    labels: [label.bug],
    due: "SLA 2h",
  },
  {
    key: "FOR-130",
    title: "Export views to CSV",
    status: "backlog",
    priority: "Medium",
    labels: [label.feature],
  },
  {
    key: "FOR-129",
    title: "Week start in calendar",
    status: "backlog",
    priority: "Low",
    agent: true,
  },
]

export const recurring = [
  { key: "FOR-140", title: "Rotate staging credentials", when: "Dec 15", status: "todo" },
  { key: "FOR-133", title: "Rotate staging credentials", when: "Dec 8", status: "done" },
  { key: "FOR-109", title: "Rotate staging credentials", when: "Dec 1", status: "done" },
]

export const projects = [
  {
    name: "Agent workspace",
    lead: "Maya Chen",
    progress: 72,
    status: "On track",
    statusColor: "#4cb782",
    target: "Jan 14",
  },
  {
    name: "macOS app",
    lead: "Leo Park",
    progress: 48,
    status: "At risk",
    statusColor: "#f2994a",
    target: "Feb 2",
  },
  {
    name: "Recurring work",
    lead: "Sam Ortiz",
    progress: 91,
    status: "On track",
    statusColor: "#4cb782",
    target: "Dec 19",
  },
]

export const milestones = [
  { name: "Private beta", done: true },
  { name: "Approvals and audit log", done: true },
  { name: "Public launch", done: false },
]

export const inbox = [
  {
    who: "Forge Agent",
    what: "opened a pull request for FOR-128",
    when: "2m",
    unread: true,
  },
  {
    who: "Maya Chen",
    what: "mentioned you in Cycle 24 retro",
    when: "18m",
    unread: true,
  },
  {
    who: "Sam Ortiz",
    what: "moved FOR-119 to Done",
    when: "1h",
    unread: false,
  },
  {
    who: "Leo Park",
    what: "asked for review on macOS app spec",
    when: "3h",
    unread: false,
  },
]

export const transcript = [
  {
    who: "Maya Chen",
    at: "04:12",
    text: "The badge still says Cycle 23 after rollover. Can we get that in this cycle?",
  },
  {
    who: "Leo Park",
    at: "04:31",
    text: "Yes. Let's have the agent take the first pass and I'll review.",
  },
]

const event = (
  type: AgentEvent["type"],
  payload: AgentEvent["payload"]
): AgentEvent => ({
  id: "00000000-0000-4000-8000-000000000001",
  sourceEventId: type,
  threadId: "00000000-0000-4000-8000-000000000002",
  runId: "00000000-0000-4000-8000-000000000003",
  sequence: 1,
  occurredAt: "2026-12-10T09:00:00.000Z",
  source: "forge",
  type,
  schemaVersion: 1,
  payload,
})

export const approvalEvent = event("approval.requested", {
  approvalId: "approval-1",
  capabilityId: "github.pull_request.create",
  risk: "write",
  summary: {
    summary: "Open a pull request on forge-app with the cycle badge fix.",
  },
})

export const artifactEvent = event("artifact.created", {
  name: "cycle-badge-fix.patch",
  contentType: "Patch · 3 files changed",
})

export const loops = [
  { name: "Weekly triage sweep", schedule: "Mondays at 9:00", next: "in 3 days" },
  { name: "Stale issue reminder", schedule: "Every day at 17:00", next: "in 6 hours" },
  { name: "Cycle summary to #eng", schedule: "End of each cycle", next: "Dec 19" },
]
