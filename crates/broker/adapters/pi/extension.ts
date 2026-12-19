// Asks forge-broker for Notices and hands them to the agent: while it is idle by starting a run,
// during a run between its turns. What is due, and to whom, is up to `forge-broker notices`.
import type { ExtensionAPI, ExtensionContext } from "@earendil-works/pi-coding-agent";
import { type ChildProcess, spawn } from "node:child_process";

/** How long a call may hold the agent up, in milliseconds. */
const LIMIT = 2_000;

/** How long until the next look at whether pi can start a run, in milliseconds. */
const PAUSE = 1_000;

/** A run the user aborted leaves the session `stopped`: it stays quiet until the next prompt. */
type State = "idle" | "running" | "stopped" | "gone";

export default function brokerNotices(pi: ExtensionAPI) {
  let state: State = "idle";
  let listener: ChildProcess | undefined;
  /** A Notice that came when it could not be handed over. The broker counts it as given. */
  let kept: string | undefined;
  let nextLook: ReturnType<typeof setTimeout> | undefined;

  /** Waits for a Notice in the background, in place of any earlier listener. */
  function listen(ctx: ExtensionContext) {
    stopListening();
    const child = ask(ctx, ["--wait"], (notice) => {
      if (listener === child) listener = undefined;
      // After the session was replaced, `pi` and `ctx` throw.
      if (notice === undefined || state === "gone") return;
      kept = joined(kept, notice);
      wake(ctx);
    });
    listener = child;
  }

  function stopListening() {
    listener?.kill("SIGKILL");
    listener = undefined;
  }

  /** Starts a run with the Notice kept, if there is one and the session is idle. */
  function wake(ctx: ExtensionContext) {
    clearTimeout(nextLook);
    if (kept === undefined || state !== "idle") return;
    if (!ctx.isIdle()) {
      // A run is starting, whose events take the Notice, or pi compacts, which may end without one.
      nextLook = setTimeout(() => wake(ctx), PAUSE);
      return;
    }
    const notice = kept;
    kept = undefined;
    pi.sendMessage(message(notice), { triggerTurn: true });
  }

  function takeKept(): string | undefined {
    const notice = kept;
    kept = undefined;
    return notice;
  }

  /** What is due now, with what was kept. It also has the broker end a leftover listener. */
  async function due(ctx: ExtensionContext): Promise<string | undefined> {
    const notice = await askNow(ctx);
    return joined(takeKept(), notice);
  }

  pi.on("session_start", (_event, ctx) => {
    if (isHeadless(ctx)) return;
    listen(ctx);
  });

  pi.on("before_agent_start", async (_event, ctx) => {
    if (isHeadless(ctx)) return;
    state = "running";
    const notice = await due(ctx);
    if (notice !== undefined) return { message: message(notice) };
  });

  pi.on("turn_end", async (event, ctx) => {
    // After a failed or aborted turn the model is not called again, so the Notice is kept.
    if (isHeadless(ctx) || event.outcome !== "completed" || ctx.signal?.aborted) return;
    const notice = event.toolResults.length > 0 ? await due(ctx) : takeKept();
    if (notice === undefined) return;
    return {
      entries: [...event.entries, { type: "custom_message", ...message(notice) }],
      // Without it, a Notice after the last turn would not reach the model in this run.
      continue: true,
    };
  });

  pi.on("agent_settled", (event, ctx) => {
    if (isHeadless(ctx)) return;
    if (event.aborted) {
      state = "stopped";
      stopListening();
      return;
    }
    state = "idle";
    if (kept === undefined) listen(ctx);
    else wake(ctx);
  });

  pi.on("session_shutdown", () => {
    state = "gone";
    clearTimeout(nextLook);
    stopListening();
  });
}

/** A helper started from an agent's shell shares its Identity Token, and would take its Notices. */
function isHeadless(ctx: ExtensionContext): boolean {
  return ctx.mode === "print" || ctx.mode === "json";
}

function message(content: string) {
  return { customType: "broker-notice", content, display: true };
}

function joined(one: string | undefined, other: string | undefined): string | undefined {
  return one !== undefined && other !== undefined ? `${one}\n\n${other}` : (one ?? other);
}

/** Asks for what is due now, and gives up at the limit. */
function askNow(ctx: ExtensionContext): Promise<string | undefined> {
  return new Promise((resolve) => {
    const child = ask(ctx, [], (notice) => {
      clearTimeout(limit);
      resolve(notice);
    });
    const limit = setTimeout(() => {
      child?.kill("SIGKILL");
      resolve(undefined);
    }, LIMIT);
  });
}

/**
 * Runs `forge-broker notices` and hands `answer` the Notice it gave, also if it was killed after
 * that, or undefined for anything else: nothing due, a newer call, or a `forge-broker` that is missing, too old or failing.
 */
function ask(
  ctx: ExtensionContext,
  flags: string[],
  answer: (notice: string | undefined) => void,
): ChildProcess | undefined {
  // Not PI_SESSION_ID, which pi sets only for its shell tool and may be that of a parent here.
  const session = `pi:${ctx.sessionManager.getSessionId()}`;
  let child: ChildProcess;
  try {
    child = spawn("forge-broker", ["notices", ...flags, "--session", session], {
      stdio: ["ignore", "pipe", "ignore"],
    });
  } catch {
    // Most failures to start are an event, but a few, such as a lack of memory, are thrown.
    queueMicrotask(() => answer(undefined));
    return undefined;
  }
  let output = "";
  child.stdout?.setEncoding("utf8").on("data", (text: string) => {
    output += text;
  });
  child.on("error", () => answer(undefined));
  child.on("close", (code, signal) => {
    // One that was killed may have printed its Notice, in one piece, and confirmed it. A Notice told
    // twice is better than one that is lost.
    const given = code === 0 || (signal === "SIGKILL" && output.endsWith("\n"));
    answer(given ? output.trimEnd() || undefined : undefined);
  });
  return child;
}
