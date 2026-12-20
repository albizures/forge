// The extension with the forge-broker that `cargo build -p forge-broker` makes, against a daemon of
// its own: what the stand-in of the other tests only claims about the command.
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import * as fs from "node:fs";
import { join, resolve } from "node:path";
import { test, type TestContext } from "node:test";
import extension from "./extension.ts";
import { Pi, isRunning, scratch, setEnvironment, until } from "./support.ts";

const REPOSITORY = resolve(import.meta.dirname, "../../../..");
const PROGRAM = resolve(
  REPOSITORY,
  process.env.CARGO_TARGET_DIR ?? "target",
  "debug/forge-broker",
);

/** Starts a daemon, and puts the program on the PATH so that each `--wait` leaves its process ID. */
async function startBroker(test: TestContext) {
  assert.ok(fs.existsSync(PROGRAM), `run cargo build -p forge-broker first, for ${PROGRAM}`);
  const directory = scratch(test);
  const listeners = join(directory, "listeners");
  fs.writeFileSync(listeners, "");
  fs.mkdirSync(join(directory, "bin"));
  fs.writeFileSync(
    join(directory, "bin", "forge-broker"),
    `#!/bin/sh
case " $* " in *" --wait "*) echo $$ >> '${listeners}' ;; esac
exec '${PROGRAM}' "$@"
`,
    { mode: 0o755 },
  );
  setEnvironment(test, "PATH", `${join(directory, "bin")}:${process.env.PATH}`);
  setEnvironment(test, "FORGE_BROKER_DIR", join(directory, "broker"));
  setEnvironment(test, "FORGE_IDENTITY", undefined);

  const daemon = spawn(PROGRAM, ["daemon", "run"], { stdio: "ignore" });
  test.after(() => daemon.kill("SIGKILL"));
  await until("the daemon", () => fs.existsSync(join(directory, "broker", "broker.sock")));
  return {
    /** The process ID of the listener that started as the `count`th, once it has. */
    listener: (count: number) =>
      until(`listener ${count}`, () => {
        const started = fs.readFileSync(listeners, "utf8").split("\n").slice(0, -1);
        return started.length >= count && Number(started[count - 1]);
      }),
  };
}

/** Runs a command as the agent of this pi session. */
function asAgent(session: string, args: string[], input = "") {
  const env = { ...process.env, AI_AGENT: "pi", PI_SESSION_ID: session };
  return execFileSync("forge-broker", args, { env, input, encoding: "utf8" });
}

test("a real Notice wakes an idle session, and reaches a working one between turns", async (t) => {
  const broker = await startBroker(t);
  const pi = new Pi(t, extension);
  await pi.start();
  asAgent(pi.id, ["register", "--name", "planner"]);
  asAgent("fixer-session", ["register", "--name", "fixer"]);

  asAgent("fixer-session", ["send", "planner", "--request"], "Which schema?");
  const [woken] = await until("a run", () => pi.woken.length > 0 && pi.woken);
  assert.equal((await pi.begun)?.message, undefined);
  assert.match(woken.content, /^New mail\. .*\nmail: c1\.1 from fixer \(Request\)\nnext: /);

  asAgent("fixer-session", ["send", "c1"], "The new one, I mean.");
  const result = await pi.endTurn();
  assert.match(result?.entries?.[0].content, /\nmail: c1\.2 from fixer\n/);
  assert.equal(await pi.endTurn(), undefined);

  await pi.settle();
  const second = await broker.listener(2);
  // Again and again, since one that only just started may count as newer than the prompt's call.
  for (let prompts = 0; isRunning(second); prompts += 1) {
    assert.ok(prompts < 1000, "prompts do not end the listener");
    assert.equal(await pi.prompt(), undefined);
  }
  await pi.settle();
  const third = await broker.listener(3);
  await pi.shutdown();
  await until("the shutdown to end the listener", () => !isRunning(third));
});

test("a real listener ends when pi is killed outright", async (t) => {
  const broker = await startBroker(t);
  const module = (name: string) => JSON.stringify(join(import.meta.dirname, name));
  const host = spawn(
    process.execPath,
    [
      "--input-type=module",
      "--eval",
      `import extension from ${module("extension.ts")};
       import { Pi } from ${module("support.ts")};
       await new Pi({ after() {} }, extension).start();`,
    ],
    { stdio: "ignore" },
  );
  t.after(() => host.kill("SIGKILL"));
  const listener = await broker.listener(1);
  await new Promise((resolve) => host.once("exit", resolve).kill("SIGKILL"));
  await until("the listener to end", () => !isRunning(listener));
});
