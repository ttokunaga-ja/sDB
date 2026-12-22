# sDB

sDB is a public, source-only education institution search page and data-processing toolkit.

This repository intentionally does **not** include downloaded Excel/PDF files, raw source data, generated CSV files, database dumps, backend containers, API keys, or database import SQL. The public scope is limited to:

- a Cloudflare Workers search app in `src/`, with its page text in `content/`
- Python scripts in `scripts/` that download MEXT public materials and convert them to CSV locally, with their tests
- documentation for the API contract, data sources, processing steps, attribution, and disclaimer

The API server, database, API-key issuing service, and generated data are operated outside this repository.

## API

`https://sdb.api.takumi-tokunaga.com` serves institutions, faculties, and departments. An API key is required.

- Without `year`, endpoints return the latest data. With `year` (for example `year=2022`), they return what was published for that fiscal year; `GET /v1/fiscal-years` lists the available range for each institution type.
- Institutions can also be found by `schoolCode`, the official MEXT school code.
- An institution keeps its `publicId` when it is renamed. Closed institutions, faculties, and departments still resolve by `publicId` and carry `deletedAt`.

The search app always uses the latest data. See the [API documentation](docs/API.md) for the full contract.

## Search App

The web app is built with React + MUI for Cloudflare Workers. The root route `/` contains only the education institution search form. Reference pages live on separate routes:

- `/overview/`
- `/api/`
- `/notices/`

Serve the web app locally:

```bash
npm install
make frontend-serve
```

Open `http://localhost:5173`. The search app always calls `https://sdb.api.takumi-tokunaga.com`.

Enter the issued API key in the search page. The key is sent as `X-API-Key` and is kept only in the current page state. It is not written to browser storage, and route changes clear the form state.

If a user does not have an API key, the search page links to the portfolio Contact page:

- [https://takumi-tokunaga.com/contact/](https://takumi-tokunaga.com/contact/)

When Firebase/AuthAPI variables are present, the search page also shows a Google sign-in button that issues and fills an API key in the current page state. For local development, set these values in `.env.local`:

- `VITE_AUTHAPI_URL`
- `VITE_FIREBASE_API_KEY`
- `VITE_FIREBASE_AUTH_DOMAIN`
- `VITE_FIREBASE_PROJECT_ID`
- `VITE_FIREBASE_APP_ID`
- `VITE_FIREBASE_STORAGE_BUCKET` (optional)
- `VITE_FIREBASE_MESSAGING_SENDER_ID` (optional)

## Cloudflare Workers

GitHub Actions deploys the tested Worker bundle from master. Run `gh workflow run deploy.yml --ref master` to redeploy.

- Cloudflare Workers project: `sdb`
- Production branch: `master`
- Build command: `npm run build`
- Build output directory: `dist`
- Custom domain: `sdb.takumi-tokunaga.com`
- API origin used by the frontend build: `https://sdb.api.takumi-tokunaga.com`

The GitHub Actions workflow requires these production environment secrets:

- `CLOUDFLARE_ACCOUNT_ID`
- `CLOUDFLARE_API_TOKEN`

Vite environment variables must be available when GitHub Actions runs `npm run build`. Add the Firebase/AuthAPI values as GitHub repository variables with the same names:

- `VITE_AUTHAPI_URL`
- `VITE_FIREBASE_API_KEY`
- `VITE_FIREBASE_AUTH_DOMAIN`
- `VITE_FIREBASE_PROJECT_ID`
- `VITE_FIREBASE_APP_ID`
- `VITE_FIREBASE_STORAGE_BUCKET` (optional)
- `VITE_FIREBASE_MESSAGING_SENDER_ID` (optional)

Setting only Cloudflare Workers environment variables is not enough for this direct-upload workflow, because Cloudflare receives the already-built `dist` directory.

The build bundles Markdown from `content/ja/` and `content/en/` into the React documentation routes. Cloudflare Workers should publish only the `dist` directory, not the repository root.

`npm run build` also prerenders the home, overview, API, notices, and legacy sources routes into static HTML so important headings, documentation text, and form labels are present before React starts.

`public/_headers` controls caching. Workers returns the prerendered routes and a 404 page for unknown paths. The build generates robots.txt and sitemap.xml from the canonical public routes. The /sources/ alias points to /notices/ and is excluded from the sitemap. Canonical, Open Graph and JSON-LD metadata follow client-side navigation.

## Accessibility And Rendering Checks

Run the frontend quality gates:

```bash
npm run lint
npm run typecheck
npm run test
npm run build
npm run lighthouse:a11y
```

`npm run test` runs the Playwright + axe accessibility check. The current accessibility and rendering policies are documented in:

- [Web accessibility review](docs/accessibility.md)
- [Rendering strategy](docs/rendering-strategy.md)

There is no Next.js / React Server Components boundary in this repository, so there are no `use client` files. The active rendering boundary is static prerendered HTML plus client-side React for interactive search behavior.

## Markdown Content

The public documentation routes are sourced from Markdown, similar to the portfolio repository's Markdown-first content workflow.

Edit these source files:

- `content/ja/overview.md`: public overview and usage instructions
- `content/ja/api.md`: public API documentation
- `content/ja/notices.md`: source attribution, processing notice, MEXT terms links, and disclaimer
- `content/en/`: the English versions of the same three pages

`docs/API.md` is the API documentation for repository readers. Keep it in step with `content/en/api.md`.

Then run:

```bash
npm run build
```

Generated files under `dist/` are ignored by Git and recreated during local serving or Cloudflare Workers builds.

## Python Data Pipeline

Install dependencies and activate the virtual environment. `make setup` also installs the npm packages:

```bash
make setup
. .venv/bin/activate
```

Fetch public MEXT source files locally:

```bash
make data-fetch
```

Generate local CSV outputs:

```bash
make data
```

Build the frontend and run the pipeline tests, which use synthetic inputs and need no downloaded file:

```bash
make check
```

All downloaded files and generated CSV outputs are written under `data/`, which is gitignored. Do not commit `data/`, `*.csv`, `*.xlsx`, `*.xls`, `*.pdf`, or `*.sql`. See the [data pipeline documentation](docs/DATA_PIPELINE.md) for each script.

## Source And Processing Notice

The data pipeline targets public materials published by the Ministry of Education, Culture, Sports, Science and Technology (MEXT), including:

- MEXT university, junior college, and technical college lists
- MEXT school-code CSV files
- MEXT high-school department classification materials

The scripts normalize those materials into institution/faculty/department-shaped CSV files for local processing. They process the latest fiscal year of each category, and also generate deterministic public IDs, approximate academic-field labels, reading/romanization search terms, and prefecture indexes. These generated outputs are processed data and are not represented as official MEXT data.

Attribution example:

> Source: Ministry of Education, Culture, Sports, Science and Technology (MEXT) public materials. Processed by sDB.

Japanese attribution example:

> 出典: 文部科学省公開資料を加工して作成

## Copyright And Terms

MEXT states that content published on the MEXT website can be used under its website terms, including reproduction, public transmission, translation/adaptation, and commercial use, subject to the stated conditions. The terms also require source attribution and a processing notice when edited or processed.

Relevant links:

- [MEXT Website Terms of Use](https://www.mext.go.jp/b_menu/1351168.htm)
- [MEXT Website Terms of Use Appendix](https://www.mext.go.jp/b_menu/1366610.htm)
- [MEXT School Code](https://www.mext.go.jp/b_menu/toukei/mext_01087.html)

This repository does not redistribute MEXT Excel/PDF/CSV files or generated CSV outputs. If you operate an API or publish processed data, display source attribution, describe the processing, and avoid presenting the result as an official MEXT service or official MEXT dataset.

## Disclaimer

This project is not affiliated with, endorsed by, or operated by MEXT. The scripts and web app are provided for technical reproducibility. The generated data may contain parsing errors, stale records, heuristic classifications, or differences from the latest official source. This repository does not provide legal advice; confirm applicable terms before redistributing source materials or processed datasets.

## Reference

- [API documentation](docs/API.md)
- [Data pipeline documentation](docs/DATA_PIPELINE.md)
- [Notices](docs/NOTICES.md)
- [Web accessibility review](docs/accessibility.md)
- [Rendering strategy](docs/rendering-strategy.md)

## AdSense

The repository variable `VITE_ADSENSE_SLOT` records the issued unit ID. A configured unit is kept hidden below the search form. The search page does not load advertising or consent scripts. Before serving ads, use a separate public document surface with no access to the API key or search form, confirm site approval, and verify consent controls there.
