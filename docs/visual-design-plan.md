# Visual design plan

Living visible design plan for the biliTickerBuy-rs Web UI. Agents update this file when UI meaningfully changes or when guidance here is wrong or thin.

## Product / brand

- Product name: biliTickerBuy-rs
- Platforms: web (static Vue 3 bundle served locally by `btb-server`, port 7860)
- App / favicon mark: browser tab favicon and Apple touch icon are generated from `assets/icon.icns` (the same icon used by the macOS app bundle Dock icon), served from `apps/webui/public/`.
- One-sentence visual direction: a calm, dense ticket-buying control console with a single sticky header and card-based task management.
- Dark and light themes share the same Nuxt UI tokens. First visit follows `prefers-color-scheme`; the header toggle is a single icon-only button (sun/moon) that switches directly between dark and light on click.
- UI stack: Vue 3 + Nuxt UI v4 components (`@nuxt/ui`), Tailwind CSS v4 tokens (`--ui-bg`, `--ui-text`, `bg-default`, `text-default`, `bg-primary`), Lucide icons via `@iconify-json/lucide`.

## Typography

- Display / hero: no marketing hero; brand mark is the header title `biliTickerBuy` (`text-base font-semibold tracking-tight`) with subtitle `B 站抢票控制台` (`text-xs text-muted`).
- Body / UI: `"Inter", system-ui, -apple-system, "PingFang SC", "Microsoft YaHei", sans-serif`.
- Log output: monospace stack (`ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace`) at `12px`, `line-height: 1.65`, with `.log-line` preserving line breaks and long tokens in dialogs. The virtualized `/log` panel uses fixed-height single-line `.log-row` entries with ellipsis and a full-text `title` tooltip; a spacer sized by total log count drives the scrollbar.

## Color

- Design tokens: Nuxt UI CSS variables (`--ui-bg`, `--ui-text`, `--ui-primary`, etc.) applied via Tailwind utilities (`bg-default`, `text-default`, `text-muted`, `border-default`, `text-primary`).
- Background treatment: flat `var(--ui-bg)` surface; the sticky header uses `bg-default/85` with `backdrop-blur` for a subtle translucency over scrolled content.
- Accents: single primary accent from Nuxt UI (`primary`), used sparingly for the brand tile (`bg-primary/15`, `ring-primary/25`), active tab link, and primary action buttons. Avoid adding new ad-hoc palettes; stay within Nuxt UI semantic colors (`primary`, `neutral`, `success`, `warning`, `error`).

## Layout principles

- Content is centered in a `max-w-6xl` column inside a `min-h-screen` page using Nuxt UI layout components (`UHeader`, `UMain`, `UContainer`).
- Sticky header (`z-30`, `border-b border-default`) holds brand, `UTabs` link-style navigation, and the theme toggle. Popups/dialogs must stack above the header (dialog overlay z-index is kept higher than the header).
- Header tabs never wrap: leading tabs stay on one row while the trailing tabs that no longer fit collapse into a `UDropdownMenu` secondary "更多" menu. When the active route is inside that menu, the trigger is highlighted and the active item is marked in the dropdown.
- The active tab underline is attached to each visible tab trigger (not the shared list-bottom indicator), so it always sits directly under the active tab title.
- One job per tab/section: 抢票任务, 日志, 代理设置, 推送设置, 检查更新, 常见问题.
- Task list uses responsive cards; the empty state centers the add-task button (icon + label) with the line "还没有任务，请添加" below it. When non-empty, the add-task button sits at the end of the list.
- Task cards show the activity name as a single-line truncated title (full name in the tooltip), then labeled info for 票档, 购票人, 账号 and 请求间隔. On-card action buttons provide 编辑任务 and 开始任务/停止任务; the card menu keeps 导出配置 and 删除任务. Status badge stays in the card header.
- Dialogs (add task, account list, add account, task logs, activity picker) use Nuxt UI modal components, with history dropdowns for cached phone numbers, addresses, and activity links.
- The edit-task dialog is available for queued/running tasks too; it shows a warning that saving stops the current run, and the footer offers a secondary "保存修改" action plus a primary "保存并运行" action that restarts the task with the saved settings.

## Action feedback

- Transient success/failure feedback never uses an in-page top notification banner (`UAlert` at the top of a tab or dialog). Instead the triggering button reflects state directly: loading (spinner + progress label such as `保存中...`) → success (`color="success"`, check icon, short label such as `已保存`/`已开始`/`已刷新`) → returns to idle after about 3 seconds. On failure the button returns to idle unchanged.
- Every success/failure also raises a `UToast` floating notification at the top-center of the viewport (`UApp :toaster="{ position: 'top-center', duration: 3000 }"`), so the message is readable without shifting page layout.
- Static advisory warnings (proxy exit sharing, shared accounts, Clash port caps, update release notes) remain non-blocking in-page `UAlert` blocks; they are not transient operation results.

## Proxy and task warnings

- Advisory/informational alerts use non-blocking `UAlert color="warning" variant="soft"` with a lucide icon and concise Chinese description; hard validation errors are shown through the button state plus a floating error toast, never as silent blocking.
- Task add/edit modal (`TaskModal`) includes the “使用 Clash 节点独立出口（每个账号固定独立端口）” checkbox (`use-clash-proxy`). When enabled, a muted helper hint (`clash-port-hint`) states the configured `clashProxyMaxPorts` cap (default 3) and the sticky-account / least-used-port reuse policy.
- Contextual modal warnings (`modal-proxy-exit-warning`, `modal-same-account-warning`) sit inside the buy-parameters section so conflicts are visible before saving.
- 抢票任务 shows top-level advisory banners between the toolbar and the task grid: `task-proxy-exit-warning` summarizes tasks that may share one proxy exit at simultaneous start (Clash same port/cap overflow, balanced-assignment overlap, fan-out pool sharing, or local direct connection) and `task-same-account-warning` warns when multiple tasks reuse one account (rate limiting even with different IPs).
- 代理设置 adds the Clash port-cap number input (`setting-clashProxyMaxPorts`, default 3, range 1–64) with helper text, and `proxy-settings-warnings` renders advisory warnings for enabled/implicit local direct exit, balanced-assignment collisions, fan-out pool sharing, and “no proxy + direct disabled”.

## Motion

- Intentional motions: sticky header backdrop blur, Nuxt UI default hover/active transitions on buttons and tabs, dialog open/close transitions.
- What not to animate: log streaming output, polling status indicators, and list data refreshes (avoid flicker/scroll-jump while tasks run).

## Key screens

| Screen / route | Platform | Purpose | Notes |
| --- | --- | --- | --- |
| 抢票任务 (`/tasks`) | Web | Task cards, account summary, add-task dialog | Default tab (`/` redirects here); empty state centers add button; shows proxy-exit/shared-account warning banners and Clash toggle in the add/edit modal |
| 日志 (`/log`) | Web | Live task log panel | `.log-panel` monospace styling; newest page on entry, older pages lazy-loaded on upward scroll, virtualized rows with total-count scrollbar |
| 代理设置 (`/proxy`) | Web | Proxy pool configuration | Form section in shared `max-w-6xl` column; includes `clashProxyMaxPorts` and advisory exit-overlap warnings |
| 推送设置 (`/settings`) | Web | Notification providers | Form section in shared `max-w-6xl` column |
| 检查更新 (`/update`) | Web | Update check, release notes/assets, and one-click local update | “立即更新” downloads/replaces the local installation, keeps configs intact, reflects progress/result on the button plus a floating toast, waits for the restarted server version and reloads; links to GitHub Releases of `CDDKL/biliTickerBuy-rs` |
| 常见问题 (`/problems`) | Web | Troubleshooting guidance and issue tracker link | Links to repository issue tracker |

## Iteration log

| Date | Change |
| --- | --- |
| 2026-12-15 | Initial plan filled in from the existing Vue 3 / Nuxt UI v4 Web UI |
| 2026-12-15 | Task edit dialog supports active tasks and adds a primary "保存并运行" footer action |
| 2026-12-15 | Each header tab maps to its own `vue-router` path (`/tasks`, `/log`, `/proxy`, `/settings`, `/update`, `/problems`) |
| 2026-12-15 | Theme toggle switches only between dark and light; first visit follows the OS color scheme |
| 2026-12-15 | Default task request interval raised to 1000ms in the add/edit modal |
| 2026-12-15 | Per-task Clash proxy egress toggle/hint, task and modal conflict warnings, and `clashProxyMaxPorts` setting with proxy-tab warnings |
| 2026-12-15 | Active header tab underline hugs the tab trigger so wrapped header rows keep the underline under the active title |
| 2026-12-15 | Inactive tabs are KeepAlive-cached without staying in the DOM, so hidden push-settings password fields no longer trigger browser save-account prompts from the task modal |
| 2026-12-15 | Browser tab favicon and Apple touch icon now use the same icon asset as the macOS Dock icon |
| 2026-12-15 | Header theme toggle reduced to a single icon-only button that switches theme on click |
| 2026-12-15 | Task log dialog body uses a fixed `60vh` height instead of `max-h`, so it no longer grows or shrinks with log line count |
| 2026-12-15 | Header tabs no longer wrap; overflowing tabs collapse into a "更多" secondary dropdown menu inside `UHeader` layout |
| 2026-12-15 | 检查更新 adds one-click local self-update with progress/error alerts and automatic reload after server restart; helper text notes configs/data are preserved |
| 2026-12-15 | Task card edit and start/stop buttons moved onto the card; info slimmed to activity name (truncated), ticket tier, buyer, account and request interval |
| 2026-12-15 | Operation results moved from top in-page notification banners to button loading/success states plus top-center floating toasts |
| 2026-12-15 | 日志 tab paginates and virtualizes logs: newest page first, older pages on upward scroll, scrollbar sized from server total |
