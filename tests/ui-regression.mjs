// Run after npm run build: node tests/ui-regression.mjs
// Uses a disposable headless Edge (or CARBONCLOCK_TEST_BROWSER) and mocked IPC.
// This does not start CarbonClock, access its database, or register OS hotkeys.
import { chromium } from "playwright-core";
import assert from "node:assert/strict";
import { createServer } from "node:http";
import { readFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import { extname, resolve, sep } from "node:path";

const root = fileURLToPath(new URL("../dist/", import.meta.url)).replace(/[\\/]$/, "");
const server = createServer(async (req, res) => {
  try {
    const path = new URL(req.url, "http://127.0.0.1").pathname;
    const file = resolve(root, path === "/" ? "index.html" : "." + path);
    if (!file.startsWith(root + sep)) throw Error("outside dist");
    const body = await readFile(file);
    res.setHeader("content-type", {
      ".html": "text/html", ".js": "text/javascript", ".css": "text/css",
    }[extname(file)] ?? "application/octet-stream");
    res.end(body);
  } catch {
    res.writeHead(404);
    res.end("not found");
  }
});
await new Promise(r => server.listen(0, "127.0.0.1", r));
let browser;
try {
  const executablePath = process.env.CARBONCLOCK_TEST_BROWSER;
  browser = await chromium.launch({
    ...(executablePath ? { executablePath } : { channel: "msedge" }),
    headless: true,
  });
  async function fixture(mode) {
    const page = await browser.newPage({ viewport: { width: 950, height: 700 } });
    const errors = [];
    page.on("pageerror", e => errors.push(String(e)));
    await page.addInitScript(mode => {
      const callbacks = new Map(), listeners = new Map();
      let id = 0, calls = 0, saves = 0;
      const sid = "11111111-1111-4111-8111-111111111111";
      const prefs = {
        theme: "dark", accent: "amber", lang: "en", pomo: false, sync_breaks: true,
        work: 25, short: 5, long: 15, cycles: 4, auto_resume: false,
        eyes: true, interval: 20, seconds: 20, show_end: true, muted: false,
        rules: [], opacity: 90, title: true, through: false, hotkey: "M", selected: sid,
      };
      const view = {
        profile: { prefs, subjects: [{ id: sid, name: "Synthetic activity", color: "", daily: 60, weekly: 300, archived: false }] },
        current: null, running: false, mini: false, through: false, rest: null,
        remaining: 0, next: null, blocked: false, ver: 0, history: 1,
        failed: false, saved: 0, notice: "", ru: false, dark: true, startup: false, qa: true,
      };
      const now = new Date();
      const day = [now.getFullYear(), String(now.getMonth()+1).padStart(2,"0"), String(now.getDate()).padStart(2,"0")].join("-");
      const session = {
        id: "synthetic", subject: sid, start: 0, end: 60000, recovered: false,
        segments: [{ date: day, ms: 60000, start: 0, end: 60000, offset: 0 }],
      };
      window.__qa = {
        view, get calls() { return calls; }, get saves() { return saves; },
        emit(event, payload) {
          for (const h of listeners.get(event) || []) callbacks.get(h)?.({ event, id: h, payload: structuredClone(payload) });
        },
      };
      window.__TAURI_INTERNALS__ = {
        metadata: { currentWindow: { label: "main" }, currentWebview: { windowLabel: "main", label: "main" } },
        transformCallback(cb) { callbacks.set(++id, cb); return id; },
        async invoke(op, args) {
          if (op === "plugin:event|listen") {
            if (mode === "fallback" && args.event === "clock") throw Error("synthetic event failure");
            listeners.set(args.event, [...(listeners.get(args.event) || []), args.handler]);
            return args.handler;
          }
          if (op === "dispatch") {
            if (args.op === "get") return structuredClone(view);
            if (args.op === "history") {
              if (mode === "history") {
                if (++calls === 1) throw Error("SQLite unavailable");
                return [structuredClone(session)];
              }
              return [];
            }
            if (args.op === "profile") {
              saves++;
              view.profile = structuredClone(args.data.value);
              view.ver++;
              window.__qa.emit("clock", view);
              return null;
            }
          }
          return null;
        },
      };
      window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };
    }, mode);
    await page.goto(`http://127.0.0.1:${server.address().port}/`);
    await page.getByRole("button", { name: "Statistics", exact: true }).waitFor();
    return { page, errors };
  }

  {
    const { page, errors } = await fixture("history");
    await page.waitForFunction(() => window.__qa.calls === 1);
    await page.getByRole("button", { name: "Statistics", exact: true }).click();
    const warning = page.getByText("History unavailable. Retrying.", { exact: true });
    await warning.waitFor({ timeout: 1000 });
    assert.equal(await page.locator(".notice-banner button").count(), 0);
    await page.waitForTimeout(3100);
    await page.evaluate(() => window.__qa.emit("clock", window.__qa.view));
    await page.waitForFunction(() => window.__qa.calls === 2);
    await page.getByText("00:01:00", { exact: true }).first().waitFor();
    await warning.waitFor({ state: "hidden" });
    assert.deepEqual(errors, []);
    await page.close();
    console.log("PASS history rejection is visible; successful same-revision retry restores totals");
  }

  {
    const { page, errors } = await fixture("archive");
    const edit = name => page.getByRole("button", { name: `Edit ${name}`, exact: true }).click();
    const row = () => page.evaluate(() => window.__qa.view.profile.subjects[0]);
    await edit("Synthetic activity");
    const modal = page.locator("dialog[open]");
    const name = modal.getByRole("textbox", { name: "Name", exact: true });
    const hours = modal.getByRole("spinbutton", { name: "Hours per day" });
    const minutes = modal.getByRole("spinbutton", { name: "Minutes per day" });
    const archive = modal.getByRole("button", { name: "Archive", exact: true });
    const unarchive = modal.getByRole("button", { name: "Unarchive", exact: true });
    await name.fill("   ");
    assert.equal(await archive.isDisabled(), true);
    await name.fill("  Renamed activity  ");
    await hours.fill("2");
    await minutes.fill("15");
    await archive.click();
    await page.waitForFunction(() => window.__qa.saves === 1);
    assert.deepEqual(await row(), {
      id: "11111111-1111-4111-8111-111111111111", name: "Renamed activity", color: "", daily: 135, weekly: 300, archived: true,
    });
    await page.getByRole("button", { name: "Archive", exact: true }).click();
    await edit("Renamed activity");
    await hours.fill("25");
    await unarchive.click();
    await modal.getByRole("alert").getByText("Check the name and goal values.").waitFor();
    assert.equal(await page.evaluate(() => window.__qa.saves), 1);
    await hours.fill("3");
    await minutes.fill("0");
    await unarchive.click();
    await page.waitForFunction(() => window.__qa.saves === 2);
    assert.equal((await row()).archived, false);
    assert.equal((await row()).daily, 180);
    await edit("Renamed activity");
    await name.fill("Renamed again");
    await name.press("Enter");
    await page.waitForFunction(() => window.__qa.saves === 3);
    assert.equal((await row()).archived, false);
    assert.equal((await row()).name, "Renamed again");
    assert.deepEqual(errors, []);
    await page.close();
    console.log("PASS archive/unarchive preserves edits, rejects invalid forms, Enter still saves");
  }
  {
    const { page, errors } = await fixture("eyes");
    const patch = async (delta) => page.evaluate(delta => {
      Object.assign(window.__qa.view,delta);
      window.__qa.emit("clock",window.__qa.view);
    },delta);
    await patch({next:59001,eyeNext:true});
    await page.getByText("Eye break in",{exact:false}).first().waitFor();
    await page.getByText("01:00",{exact:true}).first().waitFor();
    await patch({current:{id:"synthetic",subject:"11111111-1111-4111-8111-111111111111",segments:[]},running:false,next:58000,eyeNext:true});
    await page.getByText("00:58",{exact:true}).first().waitFor();
    await patch({retrying:true,next:29000});
    await page.getByText("Retry break in",{exact:false}).waitFor();
    await patch({screenPaused:true,next:null,retrying:false});
    await page.getByText("Screen unavailable",{exact:true}).waitFor();
    await page.evaluate(() => {
      const v=window.__qa.view; v.current=null;v.profile.subjects=[];v.screenPaused=false;v.next=60000;v.eyeNext=true;
      window.__qa.emit("clock",v);
    });
    await page.getByText("What will you work on?",{exact:true}).waitFor();
    await page.getByText("01:00",{exact:true}).first().waitFor();
    await page.evaluate(() => {
      const v=window.__qa.view;v.blocked=true;v.profile.prefs.muted=true;v.next=null;
      window.__qa.emit("clock",v);
    });
    await page.getByText("Breaks disabled",{exact:true}).waitFor();
    assert.deepEqual(errors,[]);
    await page.close();
    console.log("PASS eye countdown while stopped, paused, no subjects, retry, screen lock and mute");
  }

  {
    const { page, errors } = await fixture("fallback");
    await page.evaluate(() => {window.__qa.view.next=123000;window.__qa.view.eyeNext=true;});
    await page.getByText("02:03",{exact:true}).first().waitFor({timeout:3000});
    assert.equal(await page.getByText("Could not connect to CarbonClock",{exact:true}).count(),0);
    assert.deepEqual(errors,[]);
    await page.close();
    console.log("PASS event listener failure recovers by polling");
  }
} finally {
  await browser?.close();
  server.close();
}
