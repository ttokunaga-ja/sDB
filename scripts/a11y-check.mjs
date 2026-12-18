import assert from "node:assert/strict";
import AxeBuilder from "@axe-core/playwright";
import { chromium } from "playwright";
import { withStaticPreview } from "./test-server.mjs";

const routes = ["/", "/overview/", "/api/", "/notices/"];

const site = "https://sdb.takumi-tokunaga.com";
async function checkMetadata(page, route) {
  const url = site + route;
  assert.equal(
    await page.locator('link[rel="canonical"]').getAttribute("href"),
    url,
  );
  assert.equal(
    await page.locator('meta[property="og:url"]').getAttribute("content"),
    url,
  );
  const schema = JSON.parse(
    await page.locator('script[type="application/ld+json"]').textContent(),
  );
  assert.equal(schema.url, url);
  assert.equal(schema.name, await page.title());
}

function summarizeViolations(violations) {
  return violations.map((violation) => ({
    id: violation.id,
    impact: violation.impact,
    description: violation.description,
    nodes: violation.nodes.map((node) => node.target),
  }));
}

async function assertKeyboardBasics(page, baseUrl) {
  await page.goto(`${baseUrl}/`, { waitUntil: "networkidle" });
  await page.keyboard.press("Tab");
  const firstFocus = await page.evaluate(() => ({
    id: document.activeElement?.id,
    text: document.activeElement?.textContent?.trim(),
  }));
  if (!firstFocus.text?.includes("本文へスキップ")) {
    throw new Error(
      `Expected skip link to receive first focus, got ${JSON.stringify(firstFocus)}`,
    );
  }

  await page.keyboard.press("Enter");
  await page.waitForTimeout(100);
  const skippedTo = await page.evaluate(() => document.activeElement?.id);
  if (skippedTo !== "main-content") {
    throw new Error(
      `Expected skip link to move focus to main-content, got ${skippedTo}`,
    );
  }

  await page.getByRole("link", { name: "概要" }).click();
  await page.waitForURL("**/overview/");
  await page.waitForTimeout(100);
  const routeFocus = await page.evaluate(() => document.activeElement?.id);
  if (routeFocus !== "main-content") {
    throw new Error(
      `Expected SPA navigation to focus main-content, got ${routeFocus}`,
    );
  }
}

await withStaticPreview(async (baseUrl) => {
  const sitemap = await (await fetch(baseUrl + "/sitemap.xml")).text();
  assert.deepEqual(
    [...sitemap.matchAll(/<loc>([^<]+)<\/loc>/g)].map((match) => match[1]),
    routes.map((route) => site + route),
  );
  const robots = await (await fetch(baseUrl + "/robots.txt")).text();
  assert.ok(robots.includes("Sitemap: " + site + "/sitemap.xml"));
  const browser = await chromium.launch({ headless: true });
  const context = await browser.newContext({
    viewport: { width: 1280, height: 900 },
  });
  const page = await context.newPage();
  const failures = [];
  const adRequests = [];
  context.on("request", (request) => {
    if (
      /googlesyndication|doubleclick|fundingchoices|adtrafficquality/.test(
        request.url(),
      )
    )
      adRequests.push(new URL(request.url()).hostname);
  });
  if (process.env.VITE_ADSENSE_SLOT) {
    await context.route(
      /googlesyndication|doubleclick|fundingchoices|adtrafficquality/,
      (route) => route.abort(),
    );
  }

  try {
    const staticPage = await browser.newPage({ javaScriptEnabled: false });
    for (const route of [...routes, "/sources/"]) {
      await staticPage.goto(baseUrl + route);
      await checkMetadata(
        staticPage,
        route === "/sources/" ? "/notices/" : route,
      );
    }
    await staticPage.close();
    await page.goto(baseUrl + "/404.html");
    await page.locator('main a[href="/"]').click({ timeout: 4000 });
    await page.waitForURL(baseUrl + "/");
    assert.equal(
      await page.locator('meta[name="robots"]').getAttribute("content"),
      "index,follow",
    );
    await checkMetadata(page, "/");
    for (const route of routes) {
      await page.goto(`${baseUrl}${route}`, { waitUntil: "networkidle" });
      if (route === "/") {
        const field = page.locator("#sdb-api-key");
        if (await page.getByRole("alert").count())
          throw new Error("Unexpected initial warning");
        await page
          .getByRole("link", { name: "APIキーを取得" })
          .waitFor({ timeout: 3000 });
        await field.fill("invalid");
        await page.locator("#api-key-error").waitFor({ timeout: 3000 });
        await field.clear();
        await page
          .locator("#api-key-error")
          .waitFor({ state: "hidden", timeout: 3000 });
      }
      const results = await new AxeBuilder({ page }).analyze();
      if (results.violations.length > 0) {
        failures.push({
          route,
          violations: summarizeViolations(results.violations),
        });
      }
    }

    await assertKeyboardBasics(page, baseUrl);
    await checkMetadata(page, "/overview/");
    await page.setViewportSize({ width: 320, height: 800 });
    await page.getByRole("heading", { name: "同名の学校を見分ける" }).waitFor();
    if (
      await page.evaluate(
        () => document.documentElement.scrollWidth > innerWidth,
      )
    )
      throw new Error("Overview overflows at 320px");
    if (process.env.VITE_ADSENSE_SLOT) {
      await page.goto(baseUrl);
      const slot = page.locator(
        `ins[data-ad-slot="${process.env.VITE_ADSENSE_SLOT}"]`,
      );
      await slot.waitFor({ state: "attached" });
      if (await slot.isVisible())
        throw new Error("Inactive ad slot is visible");
    }
    if (adRequests.length) throw new Error("Unexpected advertising request");
  } finally {
    await context.close();
    await browser.close();
  }

  if (failures.length > 0) {
    console.error(JSON.stringify(failures, null, 2));
    process.exitCode = 1;
    return;
  }

  console.log(JSON.stringify({ status: "ok", routes }, null, 2));
});
