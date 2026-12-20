// What the tests stand in for: pi, as its 1.6.0 documentation, types and source describe it, and
// the `forge-broker` on the PATH.
import type { ExtensionAPI } from "@earendil-works/pi-coding-agent";
import type { ChildProcess } from "node:child_process";
import { randomUUID } from "node:crypto";
import { subscribe } from "node:diagnostics_channel";
import * as fs from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { TestContext } from "node:test";

// Kept from before any test mocks the timers.
const realTimeout = setTimeout;

const PATIENCE = 20_000;

/** Waits until `found` gives something, and returns that. */
export async function until<T>(what: string, found: () => T | undefined | false): Promise<T> {
  const giveUp = performance.now() + PATIENCE;
  for (;;) {
    const result = found();
    if (result !== undefined && result !== false) return result;
    if (performance.now() > giveUp) throw new Error(`waited in vain for ${what}`);
    await new Promise((resolve) => realTimeout(resolve, 5));
  }
}

export function isRunning(pid: number): boolean {
  try {
    process.kill(pid, 0);
    return true;
  } catch {
    return false;
  }
}

/** The children of this process that have yet to tell it that they ended. */
const open = new Set<ChildProcess>();

// Told of each child as it is made, whoever makes it.
subscribe("child_process", (message) => {
  const { process: child } = message as { process: ChildProcess };
  open.add(child);
  child.once("close", () => open.delete(child));
});

/** Waits until the callbacks have run for the output and the exit of a child, or of every child. */
export async function closed(pid?: number) {
  await until("the callbacks of a child that ended", () =>
    [...open].every((child) => pid !== undefined && child.pid !== pid),
  );
}

/** Blocks this process, so that none of its callbacks run, until a child of it has exited. */
export function blockUntilExited(pid: number) {
  const giveUp = performance.now() + PATIENCE;
  const pause = new Int32Array(new SharedArrayBuffer(4));
  while (!/\) Z /.test(fs.readFileSync(`/proc/${pid}/stat`, "utf8"))) {
    if (performance.now() > giveUp) throw new Error("waited in vain for a child to exit");
    Atomics.wait(pause, 0, 0, 1);
  }
}

/** A directory for this test alone. */
export function scratch(test: TestContext): string {
  const directory = fs.mkdtempSync(join(tmpdir(), "broker-pi-"));
  // Again and again while a child that is being ended still writes there.
  const options = { recursive: true, force: true, maxRetries: 10, retryDelay: 20 };
  test.after(() => fs.rmSync(directory, options));
  return directory;
}

/** Sets a variable of this process, whose environment the extension's children inherit. */
export function setEnvironment(test: TestContext, name: string, value: string | undefined) {
  const before = process.env[name];
  const put = (wanted: string | undefined) => {
    if (wanted === undefined) delete process.env[name];
    else process.env[name] = wanted;
  };
  put(value);
  test.after(() => put(before));
}

export interface Message {
  customType: string;
  content: string;
  display: boolean;
}

type Handler = (event: any, ctx: any) => any;

/** One session of pi, with one instance of the extension. */
export class Pi {
  readonly id: string = randomUUID();
  readonly mode: string;
  /** What `sendMessage` started a run with. */
  readonly woken: Message[] = [];
  /** What `sendMessage` queued into a run, where Esc would lose it. */
  readonly queued: Message[] = [];
  /** What the extension adds to the run that its `sendMessage` started, once it is known. */
  begun: Promise<{ message?: Message } | undefined> = Promise.resolve(undefined);
  compacting = false;
  #running = false;
  #abort = new AbortController();
  #settling = false;
  #deferred: Array<() => void> = [];
  #stale = false;
  #handlers = new Map<string, Handler[]>();

  constructor(test: TestContext, extension: (pi: ExtensionAPI) => void, mode = "tui") {
    test.after(() => this.#stale || this.shutdown());
    this.mode = mode;
    extension({
      on: (event: string, handler: Handler) => {
        this.#handlers.set(event, [...(this.#handlers.get(event) ?? []), handler]);
      },
      sendMessage: (message: Message, options?: { triggerTurn?: boolean }) => {
        this.#assertActive();
        this.#send(message, options);
      },
    } as unknown as ExtensionAPI);
  }

  #assertActive() {
    if (this.#stale) throw new Error("This extension ctx is stale after session replacement");
  }

  #send(message: Message, options?: { triggerTurn?: boolean }) {
    if (this.#running && options?.triggerTurn !== false) {
      this.queued.push(message);
    } else if (options?.triggerTurn && this.#settling) {
      this.#deferred.push(() => this.#send(message, options));
    } else if (options?.triggerTurn) {
      this.woken.push(message);
      this.#begin();
      this.begun = this.#emit("before_agent_start", { messageType: "custom", message });
    }
  }

  #begin() {
    this.#running = true;
    this.#abort = new AbortController();
  }

  #context() {
    const pi = this;
    return {
      get mode() {
        pi.#assertActive();
        return pi.mode;
      },
      get signal() {
        pi.#assertActive();
        return pi.#running ? pi.#abort.signal : undefined;
      },
      get sessionManager() {
        pi.#assertActive();
        return { getSessionId: () => pi.id };
      },
      isIdle() {
        pi.#assertActive();
        return !pi.#running && !pi.compacting;
      },
    };
  }

  async #emit(type: string, event: object = {}): Promise<any> {
    let result;
    for (const handler of this.#handlers.get(type) ?? []) {
      result = await handler({ type, ...event }, this.#context());
    }
    return result;
  }

  async start(reason = "startup") {
    await this.#emit("session_start", { reason });
  }

  /** The user's prompt. Returns what the extension adds to it. */
  async prompt(prompt = "Go on."): Promise<Message | undefined> {
    this.#begin();
    return (await this.#emit("before_agent_start", { messageType: "user", prompt }))?.message;
  }

  /** The end of a turn. Returns what the extension asks of pi there. */
  async endTurn({ tools = 1, outcome = "completed", entries = [] as object[] } = {}): Promise<
    { entries?: any[]; continue?: boolean } | undefined
  > {
    const toolResults = Array.from({ length: tools }, () => ({ role: "toolResult" }));
    return await this.#emit("turn_end", { toolResults, outcome, entries, continue: false });
  }

  /** The user's Esc, during a run. */
  escape() {
    this.#abort.abort();
  }

  /** The end of a run, after which pi does not go on by itself. */
  async settle() {
    const aborted = this.#abort.signal.aborted;
    this.#running = false;
    this.#settling = true;
    await this.#emit("agent_settled", { aborted });
    this.#settling = false;
    for (const action of this.#deferred.splice(0)) action();
  }

  /** The end of this session, after which its `pi` and `ctx` throw. */
  async shutdown(reason = "quit") {
    await this.#emit("session_shutdown", { reason });
    this.#stale = true;
  }
}

export interface Call {
  pid: number;
  args: string;
}

/**
 * A `forge-broker` on the PATH that writes down its calls. A `--wait` blocks until the test ends it;
 * any other call runs `plain`, a piece of shell.
 */
export class Broker {
  readonly directory: string;

  constructor(test: TestContext) {
    this.directory = scratch(test);
    fs.mkdirSync(join(this.directory, "bin"));
    fs.writeFileSync(
      join(this.directory, "bin", "forge-broker"),
      `#!/bin/sh
dir='${this.directory}'
case " $* " in
*" --wait "*)
    mkfifo "$dir/$$"
    echo "$$ $*" >> "$dir/calls"
    read -r code < "$dir/$$"
    cat "$dir/$$.text"
    if [ "$code" = hang ]; then
        echo "$$" >> "$dir/hanging"
        exec sleep 1000
    fi
    exit "$code"
    ;;
esac
echo "$$ $*" >> "$dir/calls"
. "$dir/plain"
`,
      { mode: 0o755 },
    );
    this.plain("exit 3");
    setEnvironment(test, "PATH", `${join(this.directory, "bin")}:${process.env.PATH}`);
    test.after(() => {
      for (const { pid } of this.calls()) if (isRunning(pid)) process.kill(pid, "SIGKILL");
    });
  }

  plain(script: string) {
    fs.writeFileSync(join(this.directory, "plain"), script);
  }

  plainGives(notice: string) {
    fs.writeFileSync(join(this.directory, "notice"), `${notice}\n`);
    this.plain('cat "$dir/notice"; exit 0');
  }

  calls(): Call[] {
    const file = join(this.directory, "calls");
    if (!fs.existsSync(file)) return [];
    return fs
      .readFileSync(file, "utf8")
      .split("\n")
      .slice(0, -1)
      .map((line) => {
        const space = line.indexOf(" ");
        return { pid: Number(line.slice(0, space)), args: line.slice(space + 1) };
      });
  }

  /** The arguments of each call, once there are `count` of them. */
  async called(count: number): Promise<string[]> {
    const calls = await until(`${count} calls`, () => this.calls().length >= count && this.calls());
    return calls.map(({ args }) => args);
  }

  /** The newest `--wait`, once it blocks and `count` calls were made. */
  async listener(count = 1): Promise<number> {
    await this.called(count);
    const listener = this.calls().findLast(({ args }) => args.includes("--wait"));
    if (!listener) throw new Error("nothing listens");
    return listener.pid;
  }

  /** Ends a blocked `--wait` with this exit code and output, and waits until the extension knows. */
  async end(pid: number, code: number, text = "") {
    await this.release(pid, code, text);
    await closed(pid);
  }

  /** Has a blocked `--wait` print this Notice and then hang, as while it confirms it. */
  async hangAfter(pid: number, notice: string) {
    await this.release(pid, "hang", notice);
    const file = join(this.directory, "hanging");
    await until("the listener to print", () => {
      return fs.existsSync(file) && fs.readFileSync(file, "utf8").split("\n").includes(`${pid}`);
    });
  }

  /** Lets a blocked `--wait` go on to this exit code and output. */
  async release(pid: number, code: number | "hang", text = "") {
    fs.writeFileSync(join(this.directory, `${pid}.text`), text && `${text}\n`);
    const pipe = await until("the listener to read", () => {
      try {
        return fs.openSync(
          join(this.directory, String(pid)),
          fs.constants.O_WRONLY | fs.constants.O_NONBLOCK,
        );
      } catch {
        return undefined;
      }
    });
    fs.writeSync(pipe, `${code}\n`);
    fs.closeSync(pipe);
  }
}
