/**
 * Powerline-style footer (requires a Nerd Font). Enabled by default; /powerline toggles.
 */
import type { AssistantMessage } from "@earendil-works/pi-ai";
import type { ExtensionAPI } from "@earendil-works/pi-coding-agent";
import { truncateToWidth, visibleWidth } from "@earendil-works/pi-tui";
import { basename } from "node:path";

const SEP = "\uE0B0"; // 
const SEP_R = "\uE0B2"; // 
const ICON = { dir: "\uF07B", branch: "\uE0A0", model: "\uF085", cost: "$" };

type RGB = [number, number, number];
const fg = (c: RGB) => `\x1b[38;2;${c[0]};${c[1]};${c[2]}m`;
const bg = (c: RGB) => `\x1b[48;2;${c[0]};${c[1]};${c[2]}m`;
const RESET = "\x1b[0m";

interface Seg { text: string; bg: RGB; fg: RGB }

// Catppuccin Mocha palette: https://catppuccin.com/palette
const MOCHA = {
	crust: [17, 17, 27] as RGB,
	surface1: [69, 71, 90] as RGB,
	text: [205, 214, 244] as RGB,
	blue: [137, 180, 250] as RGB,
	green: [166, 227, 161] as RGB,
	yellow: [249, 226, 175] as RGB,
	peach: [250, 179, 135] as RGB,
	mauve: [203, 166, 247] as RGB,
};
const DARK = MOCHA.crust;
const LIGHT = MOCHA.text;

function left(segs: Seg[]): string {
	let out = "";
	segs.forEach((s, i) => {
		out += bg(s.bg) + fg(s.fg) + ` ${s.text} `;
		const next = segs[i + 1];
		out += next ? bg(next.bg) + fg(s.bg) + SEP : RESET + fg(s.bg) + SEP + RESET;
	});
	return out;
}

function right(segs: Seg[]): string {
	let out = "";
	segs.forEach((s, i) => {
		const prev = i === 0 ? null : segs[i - 1];
		out += (prev ? bg(prev.bg) : "") + fg(s.bg) + SEP_R + bg(s.bg) + fg(s.fg) + ` ${s.text} `;
	});
	return out + RESET;
}

const fmt = (n: number) => (n < 1000 ? `${n}` : `${(n / 1000).toFixed(1)}k`);
const fmtCredits = (n: number) => (Number.isInteger(n) ? `${n}` : n.toFixed(1));

// Kiro credit allowance, fetched from the Kiro management API (same calls pi-provider-kiro makes).
interface KiroCredits { used: number; limit: number }
const KIRO_REGIONS = ["us-east-1", "eu-central-1"];
const KIRO_COOLDOWN_MS = 30_000;

async function fetchKiroCredits(token: string): Promise<KiroCredits | undefined> {
	const headers: Record<string, string> = { Accept: "application/json", Authorization: `Bearer ${token}` };
	if (token.startsWith("ksk_")) headers.tokentype = "API_KEY";
	for (const region of KIRO_REGIONS) {
		const base = `https://management.${region}.kiro.dev/`;
		const pr = await fetch(base + "List-Available-Profiles", {
			method: "POST",
			headers: { ...headers, "Content-Type": "application/json" },
			body: "{}",
		});
		if (!pr.ok) continue;
		const arn: string | undefined = ((await pr.json()) as any).profiles?.find((p: any) => p.arn)?.arn;
		if (!arn) continue;
		const url = new URL("Get-Usage-Limits", base);
		url.search = new URLSearchParams({ profileArn: arn, origin: "KIRO_CLI", resourceType: "CREDIT", isEmailRequired: "false" }).toString();
		const ur = await fetch(url, { headers });
		if (!ur.ok) return undefined;
		const raw = (await ur.json()) as any;
		const buckets: any[] = raw.usageBreakdownList?.length ? raw.usageBreakdownList : raw.usageBreakdown ? [raw.usageBreakdown] : [];
		const b = buckets.find((x) => x?.resourceType === "CREDIT") ?? buckets[0];
		const used = b?.currentUsageWithPrecision ?? b?.currentUsage;
		const limit = b?.usageLimitWithPrecision ?? b?.usageLimit;
		if (typeof used !== "number" || typeof limit !== "number") return undefined;
		return { used, limit };
	}
	return undefined;
}

export default function (pi: ExtensionAPI) {
	let enabled = true;
	let kiroCredits: KiroCredits | undefined;
	// Account usage when this session first saw Kiro; session usage = current - baseline.
	let kiroBaseline: number | undefined;
	let kiroLastFetch = Number.NEGATIVE_INFINITY;
	let requestRender: (() => void) | undefined;

	const refreshKiro = async (ctx: any, force: boolean) => {
		if (ctx.model?.provider !== "kiro") return;
		if (!force && Date.now() - kiroLastFetch < KIRO_COOLDOWN_MS) return;
		kiroLastFetch = Date.now();
		try {
			const token = await ctx.modelRegistry.getApiKeyForProvider("kiro");
			if (!token) return;
			kiroCredits = await fetchKiroCredits(token);
			// Set the baseline on first fetch, and again if the monthly allowance reset.
			if (kiroCredits && (kiroBaseline === undefined || kiroCredits.used < kiroBaseline)) {
				kiroBaseline = kiroCredits.used;
			}
		} catch {
			kiroCredits = undefined;
		}
		requestRender?.();
	};

	const install = (ctx: any) => {
		ctx.ui.setFooter((tui: any, _theme: any, footerData: any) => {
			requestRender = () => tui.requestRender();
			const unsub = footerData.onBranchChange(() => tui.requestRender());
			return {
				dispose: unsub,
				invalidate() {},
				render(width: number): string[] {
					let input = 0, output = 0, cost = 0;
					for (const e of ctx.sessionManager.getBranch()) {
						if (e.type === "message" && e.message.role === "assistant") {
							const m = e.message as AssistantMessage;
							input += m.usage.input;
							output += m.usage.output;
							cost += m.usage.cost.total;
						}
					}
					const branch = footerData.getGitBranch();
					const l: Seg[] = [{ text: `${ICON.dir} ${basename(process.cwd())}`, bg: MOCHA.blue, fg: DARK }];
					if (branch) l.push({ text: `${ICON.branch} ${branch}`, bg: MOCHA.green, fg: DARK });

					const r: Seg[] = [
						{ text: `↑${fmt(input)} ↓${fmt(output)}`, bg: MOCHA.surface1, fg: LIGHT },
						ctx.model?.provider === "kiro" && kiroCredits
							? {
									text: `◆ ${fmtCredits(Math.max(0, kiroCredits.used - (kiroBaseline ?? kiroCredits.used)))} session · ${fmtCredits(kiroCredits.used)} used / ${fmtCredits(Math.max(0, kiroCredits.limit - kiroCredits.used))} left`,
									bg: MOCHA.peach,
									fg: DARK,
								}
							: { text: `${ICON.cost} ${cost.toFixed(3)}`, bg: MOCHA.yellow, fg: DARK },
						{ text: `${ICON.model} ${ctx.model?.id ?? "no-model"}`, bg: MOCHA.mauve, fg: DARK },
					];
					const ls = left(l);
					const rs = right(r);
					const pad = Math.max(1, width - visibleWidth(ls) - visibleWidth(rs));
					return [truncateToWidth(ls + " ".repeat(pad) + rs, width)];
				},
			};
		});
	};

	pi.on("session_start", async (_e, ctx) => {
		kiroBaseline = undefined;
		if (enabled) install(ctx);
		void refreshKiro(ctx, true);
	});
	pi.on("model_select", async (_e, ctx) => void refreshKiro(ctx, true));
	pi.on("agent_end", async (_e, ctx) => void refreshKiro(ctx, false));

	pi.registerCommand("powerline", {
		description: "Toggle powerline footer",
		handler: async (_a, ctx) => {
			enabled = !enabled;
			if (enabled) install(ctx);
			else ctx.ui.setFooter(undefined);
			ctx.ui.notify(`Powerline footer ${enabled ? "on" : "off"}`, "info");
		},
	});
}
