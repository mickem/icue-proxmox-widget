// Renders the marketplace thumbnail and gallery (1920x960 PNG) into docs/gallery/.
//
//   node docs/gallery/render.mjs [path\to\pvestatus.exe]
//
// Starts `pvestatus serve --demo` on port 47611 (so a running pvestatus on 47610 is left
// alone), drives headless Edge or Chrome over the DevTools protocol, and captures each image
// only once every widget frame on it shows data: a fixed delay is not enough, because frames
// inside a 3D-transformed layer sometimes paint late. Node 22+ (global WebSocket and fetch).

import { spawn } from "node:child_process";
import { existsSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, "..", "..");
const PORT = 47611;
const DEBUG_PORT = 9334;

const IMAGES = [
	{ file: "thumbnail", layout: "xl", hero: "1", a: "",
	  title: "Free Proxmox Dashboard", accent: "Proxmox", sub: "Your homelab on the Xeneon Edge. What needs you on top.",
	  chips: "Proxmox VE|Backup Server|Datacenter Manager" },
	{ file: "1-overview-xl", layout: "xl", a: "",
	  eyebrow: "Extra large slot", title: "Your whole homelab", accent: "homelab",
	  sub: "Every server, what needs you, the fullest storage and the busiest guests." },
	{ file: "2-nodes-large", layout: "large", a: "tab=nodes",
	  eyebrow: "Large slot · Nodes", title: "Every node, every task", accent: "node",
	  sub: "CPU, RAM and disk, uptime, load and version, with the recent tasks beside them." },
	{ file: "3-guests-xl", layout: "xl", a: "tab=guests",
	  eyebrow: "Extra large slot · Guests", title: "Every VM and container", accent: "VM",
	  sub: "Running first, with CPU, RAM, tags, HA state and locks." },
	{ file: "4-storage-medium", layout: "medium", a: "tab=storage", scale: "0.78", x: "150", y: "330",
	  eyebrow: "Medium slot · Storage", title: "Know before it fills", accent: "fills",
	  sub: "Fullest first, with when it fills, garbage collection and verify." },
	{ file: "5-backups-large", layout: "large", a: "tab=backups",
	  eyebrow: "Large slot · Backups", title: "Every backup, oldest first", accent: "oldest first",
	  sub: "Coloured by age, with the guests that have no backup at all." },
	{ file: "6-several", layout: "several", a: "", b: "view=storage", c: "view=guests&guestFilter=running",
	  eyebrow: "Place several", title: "One page per widget", accent: "per widget",
	  sub: "The overview in one slot, storage and running guests in others." },
	{ file: "7-small", layout: "small", a: "", b: "view=remotes", scale: "0.85", x: "150", y: "315",
	  eyebrow: "Small slot · Touch", title: "Tap to turn the page", accent: "Tap",
	  sub: "Tabs even in the smallest slot; a dot says where something needs you." },
	{ file: "8-vertical", layout: "vertical", a: "textSize=large", b: "view=storage", c: "view=backups",
	  scale: "0.46", x: "1180", y: "60",
	  eyebrow: "Upright", title: "Across or upright", accent: "upright",
	  sub: "Every slot size, either way round." }
];

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

const exe = process.argv[2] || [join(root, "dist", "pvestatus.exe"), join(root, "daemon", "target", "release", "pvestatus.exe")].find(existsSync);
if (!exe || !existsSync(exe)) throw new Error("pvestatus.exe not found: run build.ps1 first, or pass its path");
const browser = [
	join(process.env["ProgramFiles(x86)"] || "", "Microsoft", "Edge", "Application", "msedge.exe"),
	join(process.env.ProgramFiles || "", "Microsoft", "Edge", "Application", "msedge.exe"),
	join(process.env.ProgramFiles || "", "Google", "Chrome", "Application", "chrome.exe")
].find(existsSync);
if (!browser) throw new Error("Edge or Chrome not found");

const server = spawn(exe, ["serve", "--demo", "--port", String(PORT)], { stdio: "ignore" });
const profile = mkdtempSync(join(tmpdir(), "pvestatus-gallery-"));
const edge = spawn(browser, ["--headless=new", "--disable-gpu", "--hide-scrollbars", `--remote-debugging-port=${DEBUG_PORT}`,
	`--user-data-dir=${profile}`, "--window-size=1920,960", "about:blank"], { stdio: "ignore" });

try {
	// Connect to the page target.
	let targets;
	for (let i = 0; i < 60 && !targets; i++) {
		try { targets = await (await fetch(`http://127.0.0.1:${DEBUG_PORT}/json`)).json(); } catch { await sleep(250); }
	}
	const page = targets.find((t) => t.type === "page");
	const ws = new WebSocket(page.webSocketDebuggerUrl);
	await new Promise((r) => (ws.onopen = r));
	let nextId = 0;
	const pending = new Map();
	// The widget frames are cross-origin, so they run as targets of their own: auto-attach
	// to them and keep one session per frame.
	const frameSessions = new Set();
	ws.onmessage = (m) => {
		const d = JSON.parse(m.data);
		if (d.id && pending.has(d.id)) { pending.get(d.id)(d); pending.delete(d.id); }
		if (d.method === "Target.attachedToTarget" && d.params.targetInfo.type === "iframe") frameSessions.add(d.params.sessionId);
		if (d.method === "Target.detachedFromTarget") frameSessions.delete(d.params.sessionId);
	};
	const send = (method, params = {}, sessionId) => new Promise((r) => {
		const id = ++nextId; pending.set(id, r);
		ws.send(JSON.stringify(sessionId ? { id, method, params, sessionId } : { id, method, params }));
	});
	await send("Page.enable");
	await send("Target.setAutoAttach", { autoAttach: true, waitForDebuggerOnStart: false, flatten: true });
	await send("Emulation.setDeviceMetricsOverride", { width: 1920, height: 960, deviceScaleFactor: 1, mobile: false });

	// Wait for the demo server.
	for (let i = 0; i < 40; i++) { try { await fetch(`http://127.0.0.1:${PORT}/healthz`); break; } catch { await sleep(250); } }

	const compose = pathToFileURL(join(here, "compose.html")).href;
	for (const img of IMAGES) {
		const q = new URLSearchParams({ ...Object.fromEntries(Object.entries(img).filter(([k]) => k !== "file")), port: String(PORT) });
		const frames = ["a", "b", "c"].filter((k) => k in img).length;
		await send("Page.navigate", { url: `${compose}?${q}` });
		// Ready when every widget frame has left its "Connecting…" notice and drawn its body.
		let ready = 0;
		for (let i = 0; i < 60 && ready < frames; i++) {
			await sleep(250);
			ready = 0;
			for (const sid of frameSessions) {
				const r = await send("Runtime.evaluate", { returnByValue: true,
					expression: `location.port === "${PORT}" && !!document.querySelector("#app:not(.notice) #body > *")` }, sid);
				if (r.result?.result?.value === true) ready++;
			}
		}
		if (ready < frames) throw new Error(`${img.file}: only ${ready} of ${frames} widget frames drew their data`);
		await sleep(800); // let the 3D layer composite
		const shot = await send("Page.captureScreenshot", { format: "png" });
		const buf = Buffer.from(shot.result.data, "base64");
		writeFileSync(join(here, `${img.file}.png`), buf);
		console.log(`${(img.file + ".png").padEnd(22)} ${buf.length.toLocaleString("en").padStart(9)} bytes`);
	}
	ws.close();
} finally {
	edge.kill();
	server.kill();
	await sleep(500);
	try { rmSync(profile, { recursive: true, force: true }); } catch { /* the browser may still hold it */ }
}
