# Forge website

The Forge marketing homepage. It is a React + Tailwind page that renders the app's own components from `apps/forge/src` (status, priority, and assignee marks, buttons, badges, switches, progress, the agent approval and artifact cards), fed with sample data. When those components change in the app, the website picks the change up on its next build.

`vite.config.ts` points the `@/` alias at `apps/forge/src`, and `src/styles.css` imports the app's stylesheet and theme tokens. Tailwind scans only the app components the site renders (the `@source` lines in `src/styles.css`). Add a line there when you render a new app component.

From the repository root:

```sh
bun install
bun run --cwd apps/website dev
bun run --cwd apps/website build
bun run --cwd apps/website preview
```

The website runs at http://127.0.0.1:4400. Deploy `apps/website/dist` as a static site. The app stays at https://app.forgenow.tech, and the calls to action link to its `/login` and `/signup` routes. No app credentials or backend are required.
