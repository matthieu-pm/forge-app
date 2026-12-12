# Forge homepage

## Brief
A product-led, dark marketing homepage for Forge, the issue tracker and agent workspace. Its proportions and section rhythm follow the conventions of leading product-tool homepages: a left-aligned hero over a wide app preview, then sections built from bordered card grids. All copy and visuals are Forge's own, and every product visual is built from the real app's components. English; no invented customers, quotes, metrics, or availability claims.

## Structure
```
Header      Forge                         Issues · Planning · Agents · Docs and calls | Log in · Sign up
Hero        two-line headline (52px), Start building · Take the tour              New · announcement pill
            framed app preview (1312px at 1440): sidebar + grouped issues, floating Ask Forge panel
            Works with: GitHub, Claude, OpenAI Codex, Google Meet, Microsoft Teams, Zoom
Issues      3 cards: Triage (working Accept/Decline) · SLAs · Recurring issues
Planning    2 cards (3:2): Cycles · Projects and milestones
Agents      2 cards (3:2): Forge Agent run with artifact and approval · Loops (working switches)
Context     3 cards: Inbox · Documents · Calls
Platform    3 text columns: Public API · Call imports · macOS app
Closing     centered two-line headline, Start building · Download for macOS
Footer      wordmark, Product / App / Account columns
```

## System
Stack: Vite, React 19, Tailwind 4. `@/` resolves to `apps/forge/src`.
Containers: text at 1344px max with 32px padding; card grids at 1376px max with 16px padding, so grids sit 32px wider than text.
Section heading: 32px semibold, white first line and #8a8f98 second line. 192px above each section, 64px to its grid.
Card grid: 10px radius, hairline dividers from a 1px gap over white/8%. Each card is at least 440px tall: a visual on top, then a caption (17px, bold title and gray sentence) and a round arrow that links to the matching app route.
Theme: the app's `.dark` tokens with a #08090a page. Accent is the app primary, #5e6ad2.
Type: Geist Variable, from the app.
Motion: the hero preview settles from a slight tilt on load; headings and grids fade up once. Both are off for reduced motion.
Data: `src/data.ts`. Statuses come from the app's `initialTeamStatuses()`. Integration logos are the app's own assets, limited to integrations Forge supports today.
