# FINDLY website

A static site: plain HTML and CSS in `public/`, no build step and no JavaScript.
It uses no third-party scripts, analytics, or external fonts, so the CSP blocks all scripts.

## Deploy

**Cloudflare Pages**: create a project and set *Build output directory* = `apps/web/public`, with no build command.
`public/_headers` applies the security headers.

**Vercel**: import the repo, set *Root directory* = `apps/web`. `vercel.json` sets the output dir and headers.

**Local preview**: `npx serve apps/web/public` or `python3 -m http.server -d apps/web/public 8080`.

## Before launch

- Replace `https://github.com/findly-app/findly` and `support@findly.app` with the real repository and support address.
- Fill in the bracketed fields in `privacy.html` and have them reviewed.
- Screenshots in `public/screens/` were captured from the real app (`docs/screenshots/`). Recapture them when the UI changes.
- Keep every claim on the page true for the released build. The FAQ performance numbers come from `eval/results_scale_20k.json`.
