import assert from "node:assert/strict";
import * as fs from "node:fs";
import { join } from "node:path";
import { test } from "node:test";
import extension from "./extension.ts";
import { Broker, Pi, blockUntilExited, closed, isRunning, scratch, setEnvironment, until } from "./support.ts";

const NOTICE = "New mail. This is an automated notice.\nmail: c2.1 from fixer (Request)";
const OTHER = "New mail. This is an automated notice.\nmail: c3.1 from reviewer";

const PLAIN = (pi: Pi) => `notices --session pi:${pi.id}`;
const WAIT = (pi: Pi) => `notices --wait --session pi:${pi.id}`;

test("an idle session listens from its start, and mail starts a run", async (t) => {
  const broker = new Broker(t);
  const pi = new Pi(t, extension);
  await pi.start();
  const listener = await broker.listener();
  assert.deepEqual(await broker.called(1), [WAIT(pi)]);

  await broker.end(listener, 0, NOTICE);
  const [woken] = await until("a run", () => pi.woken.length > 0 && pi.woken);
  assert.equal(woken.content, NOTICE);
  assert.equal(woken.display, true);
  assert.deepEqual(pi.queued, []);
  // As at any start of a run, for a listener that another extension's run leaves behind.
  assert.deepEqual(await broker.called(2), [WAIT(pi), PLAIN(pi)]);
});

test("a prompt and each batch of tool calls ask at once, and a settled run listens", async (t) => {
  const broker = new Broker(t);
  const pi = new Pi(t, extension);
  await pi.start();
  await broker.end(await broker.listener(), 4);

  assert.equal(await pi.prompt(), undefined);
  assert.equal(await pi.endTurn({ tools: 2 }), undefined);
  // The last turn, which called no tools: what is due then reaches the listener.
  assert.equal(await pi.endTurn({ tools: 0 }), undefined);
  assert.deepEqual(await broker.called(3), [WAIT(pi), PLAIN(pi), PLAIN(pi)]);

  await pi.settle();
  await broker.listener(4);
  assert.deepEqual(await broker.called(4), [WAIT(pi), PLAIN(pi), PLAIN(pi), WAIT(pi)]);
});

test("a Notice due at a prompt goes with it, and one due after tool calls comes from turn_end", async (t) => {
  const broker = new Broker(t);
  const pi = new Pi(t, extension);
  broker.plainGives(NOTICE);
  assert.deepEqual(await pi.prompt(), {
    customType: "broker-notice",
    content: NOTICE,
    display: true,
  });

  const proposed = { type: "custom", customType: "of another extension" };
  broker.plainGives(OTHER);
  assert.deepEqual(await pi.endTurn({ entries: [proposed] }), {
    entries: [
      proposed,
      { type: "custom_message", customType: "broker-notice", content: OTHER, display: true },
    ],
    continue: true,
  });
  assert.deepEqual([pi.woken, pi.queued], [[], []]);
});

test("an aborted run leaves nothing listening until the next prompt", async (t) => {
  const broker = new Broker(t);
  const pi = new Pi(t, extension);
  await pi.start();
  // A listener that its broker, stopped or hanging, never ended.
  const leftover = await broker.listener();
  await pi.prompt();
  pi.escape();
  await pi.endTurn();
  await pi.settle();
  await until("the leftover listener to end", () => !isRunning(leftover));

  await pi.prompt();
  await pi.settle();
  await broker.listener(4);
  assert.deepEqual(await broker.called(4), [WAIT(pi), PLAIN(pi), PLAIN(pi), WAIT(pi)]);
});

test("a Notice that comes as a run starts waits for the end of the turn", async (t) => {
  const broker = new Broker(t);
  const pi = new Pi(t, extension);
  await pi.start();
  const listener = await broker.listener();
  await pi.prompt();
  await broker.end(listener, 0, NOTICE);

  broker.plainGives(OTHER);
  const result = await pi.endTurn();
  assert.deepEqual(result?.entries?.map(({ content }) => content), [`${NOTICE}\n\n${OTHER}`]);
  assert.equal(result?.continue, true);
  broker.plain("exit 3");
  assert.equal(await pi.endTurn(), undefined);
  assert.deepEqual([pi.woken, pi.queued], [[], []]);
});

test("a Notice kept until the last turn has the model called again", async (t) => {
  const broker = new Broker(t);
  const pi = new Pi(t, extension);
  await pi.start();
  const listener = await broker.listener();
  await pi.prompt();
  await broker.end(listener, 0, NOTICE);

  const result = await pi.endTurn({ tools: 0 });
  assert.deepEqual(result?.entries?.map(({ content }) => content), [NOTICE]);
  assert.equal(result?.continue, true);
  await broker.called(2);
});

test("a Notice kept through a failed run starts one once it settles", async (t) => {
  const broker = new Broker(t);
  const pi = new Pi(t, extension);
  await pi.start();
  const listener = await broker.listener();
  await pi.prompt();
  await broker.end(listener, 0, NOTICE);

  assert.equal(await pi.endTurn({ tools: 0, outcome: "error" }), undefined);
  await pi.settle();
  assert.deepEqual(pi.woken.map(({ content }) => content), [NOTICE]);
  assert.deepEqual(pi.queued, []);
});

test("a Notice kept through an aborted run goes with the next prompt", async (t) => {
  const broker = new Broker(t);
  const pi = new Pi(t, extension);
  await pi.start();
  const listener = await broker.listener();
  await pi.prompt();
  await broker.end(listener, 0, NOTICE);

  pi.escape();
  assert.equal(await pi.endTurn({ tools: 0, outcome: "aborted" }), undefined);
  await pi.settle();
  assert.deepEqual([pi.woken, pi.queued], [[], []]);
  assert.equal((await pi.prompt())?.content, NOTICE);
});

test("a Notice that comes while pi compacts starts a run once it is done", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const broker = new Broker(t);
  const pi = new Pi(t, extension);
  await pi.start();
  pi.compacting = true;
  await broker.end(await broker.listener(), 0, NOTICE);
  t.mock.timers.tick(1000);
  assert.deepEqual([pi.woken, pi.queued], [[], []]);
  pi.compacting = false;
  t.mock.timers.tick(1000);
  assert.deepEqual(pi.woken.map(({ content }) => content), [NOTICE]);
});

test("a Notice still kept when the session is replaced is dropped without an error", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const broker = new Broker(t);
  const pi = new Pi(t, extension);
  await pi.start();
  pi.compacting = true;
  await broker.end(await broker.listener(), 0, NOTICE);
  await pi.shutdown("new");
  t.mock.timers.tick(1000);
  assert.deepEqual([pi.woken, pi.queued], [[], []]);
});

test("a Notice printed by a listener that an abort ends goes with the next prompt", async (t) => {
  const broker = new Broker(t);
  const pi = new Pi(t, extension);
  await pi.start();
  const listener = await broker.listener();
  await pi.prompt();
  await broker.hangAfter(listener, NOTICE);
  pi.escape();
  await pi.settle();
  await closed(listener);
  assert.deepEqual([pi.woken, pi.queued], [[], []]);
  assert.equal((await pi.prompt())?.content, NOTICE);
});

test("a Notice printed by a listener that a new one replaces starts a run", async (t) => {
  const broker = new Broker(t);
  const pi = new Pi(t, extension);
  await pi.start();
  const listener = await broker.listener();
  await pi.prompt();
  await broker.hangAfter(listener, NOTICE);
  await pi.settle();
  await closed(listener);
  assert.deepEqual(pi.woken.map(({ content }) => content), [NOTICE]);
  assert.deepEqual(pi.queued, []);
});

test("a Notice printed by a listener that the end of the session kills is dropped", async (t) => {
  const broker = new Broker(t);
  const pi = new Pi(t, extension);
  await pi.start();
  const listener = await broker.listener();
  await broker.hangAfter(listener, NOTICE);
  await pi.shutdown("new");
  await closed(listener);
  assert.deepEqual([pi.woken, pi.queued], [[], []]);
});

test("the end of the session kills the listener", async (t) => {
  const broker = new Broker(t);
  const pi = new Pi(t, extension);
  await pi.start();
  const listener = await broker.listener();
  await pi.shutdown("new");
  await until("the listener to end", () => !isRunning(listener));
});

test("what arrives after the session was replaced is ignored", async (t) => {
  const broker = new Broker(t);
  const pi = new Pi(t, extension);
  await pi.start();
  const listener = await broker.listener();
  // Its exit and output are there for the extension's callbacks, which have not run yet.
  await broker.release(listener, 0, NOTICE);
  blockUntilExited(listener);
  await pi.shutdown("resume");
  // An error in a callback would fail this test as an uncaught exception.
  await closed(listener);
  assert.deepEqual([pi.woken, pi.queued], [[], []]);
});

for (const mode of ["print", "json"]) {
  test(`nothing is called in ${mode} mode`, async (t) => {
    const broker = new Broker(t);
    const headless = new Pi(t, extension, mode);
    await headless.start();
    await headless.prompt();
    await headless.endTurn();
    await headless.settle();
    await headless.shutdown();

    const interactive = new Pi(t, extension, "rpc");
    await interactive.prompt();
    assert.deepEqual(await broker.called(1), [PLAIN(interactive)]);
  });
}

test("the environment does not say which session asks", async (t) => {
  const broker = new Broker(t);
  setEnvironment(t, "PI_SESSION_ID", "of-a-parent");
  const pi = new Pi(t, extension);
  await pi.prompt();
  await pi.settle();
  await broker.listener(2);
  assert.deepEqual(await broker.called(2), [PLAIN(pi), WAIT(pi)]);
});

/** Runs through every event, and shows that the agent was told nothing. */
async function undisturbed(pi: Pi) {
  await pi.start();
  assert.equal(await pi.prompt(), undefined);
  assert.equal(await pi.endTurn(), undefined);
  await pi.settle();
  await closed();
  assert.deepEqual([pi.woken, pi.queued], [[], []]);
}

test("a missing forge-broker leaves the agent undisturbed", async (t) => {
  setEnvironment(t, "PATH", scratch(t));
  const pi = new Pi(t, extension);
  await undisturbed(pi);
});

test("a forge-broker too old to know notices leaves the agent undisturbed", async (t) => {
  const broker = new Broker(t);
  const usage = "echo 'on stdout'; echo \"error: unrecognized subcommand 'notices'\" >&2; exit 2";
  fs.writeFileSync(join(broker.directory, "bin", "forge-broker"), `#!/bin/sh\n${usage}\n`);
  await undisturbed(new Pi(t, extension));
});

test("a hanging forge-broker holds the agent up for 2 s", async (t) => {
  const broker = new Broker(t);
  broker.plain('trap "" TERM; echo "New mail."; exec sleep 1000');
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const pi = new Pi(t, extension);
  let done = false;
  const prompt = pi.prompt().finally(() => (done = true));
  await broker.called(1);
  t.mock.timers.tick(1999);
  // Every promise that the tick resolved has had its callbacks run by then.
  await new Promise((resolve) => setImmediate(resolve));
  assert.equal(done, false);
  t.mock.timers.tick(1);
  assert.equal(await prompt, undefined);
  await until("the call to end", () => !isRunning(broker.calls()[0].pid));
});
