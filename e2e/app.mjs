import { execFileSync, spawn } from "node:child_process";
import { existsSync, mkdirSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";

const DRIVER = "http://127.0.0.1:4444";
const ELEMENT = "element-6066-11e4-a52e-4f735466cecf";
const exe = process.platform === "win32" ? ".exe" : "";
export const binary = resolve(process.env.MES_BINARY ?? `target/debug/mass-email-sender${exe}`);

async function call(method, path, body, limit = 30_000) {
  const options = { method, body: body && JSON.stringify(body), signal: AbortSignal.timeout(limit) };
  const reply = await fetch(DRIVER + path, options).catch((e) => {
    throw new Error(`${method} ${path}: ${e.message}`);
  });
  const { value } = await reply.json();
  if (!reply.ok) throw new Error(`${path}: ${value.error} ${value.message}`);
  return value;
}

function descendants(pid) {
  const [command, ...args] = process.platform === "win32"
    ? ["powershell", "-NoProfile", "-Command", "Get-CimInstance Win32_Process | % { \"$($_.ProcessId) $($_.ParentProcessId)\" }"]
    : ["ps", "-eo", "pid=,ppid="];
  const all = execFileSync(command, args, { encoding: "utf8" }).trim().split("\n").map((line) => line.trim().split(/\s+/).map(Number));
  const below = (parent) => all.filter(([, p]) => p === parent).flatMap(([child]) => [child, ...below(child)]);
  return below(pid);
}

/** Drives the real program through the WebDriver interface of its web view. */
export class App {
  static async start(dataDir, env = {}) {
    if (!existsSync(binary)) throw new Error(`${binary} is missing. Run: npm run build -- --debug --no-bundle`);
    if (await call("GET", "/status").catch(() => null)) throw new Error("Another tauri-driver is running. Stop it first.");
    const app = new App();
    app.driver = spawn("tauri-driver", [], { env: { ...process.env, MES_DATA_DIR: dataDir, ...env }, stdio: "inherit" });
    for (let i = 0; ; i++) {
      try {
        await call("GET", "/status");
        break;
      } catch (e) {
        if (i > 50) throw e;
        await sleep(100);
      }
    }
    // The first start on a fresh machine can take much longer than the later ones.
    const capabilities = { alwaysMatch: { "tauri:options": { application: binary } } };
    const session = await call("POST", "/session", { capabilities }, 120_000);
    app.session = `/session/${session.sessionId}`;
    return app;
  }

  /** Ends the program for certain: a copy left behind would answer in place of the next one. */
  async stop() {
    const started = descendants(this.driver.pid);
    await call("DELETE", this.session).catch(() => {});
    for (const pid of [this.driver.pid, ...started]) {
      try {
        process.kill(pid, "SIGKILL");
      } catch {
        // It has ended by itself.
      }
    }
    await sleep(500);
  }

  run(script, ...args) {
    return call("POST", `${this.session}/execute/sync`, { script, args });
  }

  /** Calls a command directly, for what a native file dialog would do. */
  async invoke(command, args) {
    const script = `const done = arguments[2];
      window.__TAURI_INTERNALS__.invoke(arguments[0], arguments[1]).then((ok) => done({ ok }), (error) => done({ error }));`;
    const { ok, error } = await call("POST", `${this.session}/execute/async`, { script, args: [command, args] });
    if (error) throw new Error(JSON.stringify(error));
    return ok;
  }

  async until(what, check, limit = 10_000) {
    const end = Date.now() + limit;
    for (;;) {
      const value = await check().catch(() => null);
      if (value) return value;
      if (Date.now() > end) throw new Error(`Waited in vain for ${what}. The window shows:\n${await this.text()}`);
      await sleep(50);
    }
  }

  text = () => this.run("return document.body.innerText");
  see = (text, limit) => this.until(`"${text}"`, async () => (await this.text()).includes(text), limit);

  /** XPath, because it can look for text. */
  async find(xpath) {
    const found = await this.until(xpath, async () => {
      const all = await call("POST", `${this.session}/elements`, { using: "xpath", value: xpath });
      return all[0];
    });
    return found[ELEMENT];
  }

  async click(xpath) {
    // A dialog that is still closing covers what is behind it for a moment.
    await this.until(`a click on ${xpath}`, async () => {
      await call("POST", `${this.session}/element/${await this.find(xpath)}/click`, {});
      return true;
    });
  }

  button = (text) => this.click(`(//dialog[@open]//button[normalize-space()="${text}"] | //button[normalize-space()="${text}"][not(ancestor::dialog)][not(//dialog[@open])])[1]`);

  async fill(id, text) {
    const element = await this.find(`//*[@id="${id}"]`);
    await call("POST", `${this.session}/element/${element}/clear`, {});
    await call("POST", `${this.session}/element/${element}/value`, { text: text.replaceAll("\n", "\uE007") }); // the Enter key
  }

  async choose(id, value) {
    await this.run(
      `const e = document.getElementById(arguments[0]); e.value = arguments[1]; e.dispatchEvent(new Event("change", { bubbles: true }));`,
      id, value,
    );
  }

  async screenshot(name) {
    if (!process.env.SCREENSHOTS) return;
    mkdirSync(process.env.SCREENSHOTS, { recursive: true });
    await sleep(200);
    writeFileSync(`${process.env.SCREENSHOTS}/${name}.png`, Buffer.from(await call("GET", `${this.session}/screenshot`), "base64"));
  }
}
