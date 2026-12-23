// Another program that drives a Cadenza session, without a terminal. It has an agent do one thing
// after another, and prints what was applied of its policy, what the agent said, and how each turn
// ended.
//
//     node host.ts claude "What is this project?"

import { spawn } from "node:child_process";
import { once } from "node:events";
import { createInterface } from "node:readline";
import { parseArgs } from "node:util";

type Json = Record<string, any>;

/** A call that came to nothing. `error.data.reason` is a word for the program, the rest for people. */
class Failure extends Error {
  constructor(error: Json) {
    super(`${error.message} (${error.data.reason})`);
  }
}

class Session {
  calls = 0;
  waiting = new Map<number, PromiseWithResolvers<any>>();
  turns = new Map<number, { said: string; ended: PromiseWithResolvers<string> }>();
  cadenza;
  gone;
  answer;

  constructor(program: string, answer: (request: Json) => Json) {
    this.answer = answer;
    this.cadenza = spawn(program, ["--headless"], { stdio: ["pipe", "pipe", "inherit"] });
    this.gone = once(this.cadenza, "close");
    createInterface({ input: this.cadenza.stdout }).on("line", (line) => this.hear(JSON.parse(line)));
  }

  call(method: string, params: Json = {}): Promise<any> {
    const id = ++this.calls;
    const result = Promise.withResolvers<any>();
    this.waiting.set(id, result);
    this.cadenza.stdin.write(JSON.stringify({ jsonrpc: "2.0", id, method, params }) + "\n");
    return result.promise;
  }

  hear({ id, method, params, result, error }: Json) {
    if (method === "request" && params.to === "host") {
      // Right away: one can come before `start` is answered.
      this.call("answer", { request: params.request, ...this.answer(params) });
    } else if (method === "message" && params.by === "agent" && params.turn) {
      this.turn(params.turn).said += params.text;
    } else if (method === "turn" && params.state === "ended") {
      this.turn(params.turn).ended.resolve(params.ending);
    } else if (!method) {
      const call = this.waiting.get(id);
      this.waiting.delete(id);
      error ? call?.reject(new Failure(error)) : call?.resolve(result);
    }
  }

  turn(number: number) {
    const turn = this.turns.get(number) ?? { said: "", ended: Promise.withResolvers<string>() };
    this.turns.set(number, turn);
    return turn;
  }

  /** Has the agent do `text`, for `limit` seconds at most. Gives what it said, and the ending. */
  async do(text: string, limit: number) {
    const turn = this.turn((await this.call("prompt", { text })).turn);
    // It fails when the turn has just ended by itself.
    const stop = setTimeout(() => this.call("cancel").catch(() => {}), limit * 1000);
    const ending = await turn.ended.promise;
    clearTimeout(stop);
    return { said: turn.said, ending };
  }
}

const { values, positionals } = parseArgs({
  allowPositionals: true,
  options: {
    command: { type: "boolean", default: false }, // start the agent by this command
    allow: { type: "boolean", default: false }, // allow what the agent asks for, each time
    limit: { type: "string", default: "600" }, // stop a turn that takes longer, in seconds
    cadenza: { type: "string", default: "cadenza-acp" }, // the program itself
  },
});
const [agent, ...prompts] = positionals;

const session = new Session(values.cadenza, (request) => {
  // A real host decides by what it is asked.
  const effect = values.allow ? "allow_once" : "reject_once";
  const option = request.options?.find((option: Json) => option.effect === effect);
  return option ? { option: option.id } : {};
});
try {
  const begun = await session.call("start", {
    protocol: 1,
    agent: { [values.command ? "command" : "name"]: agent },
    cwd: process.cwd(),
    policy: {
      effort: { value: "low", need: "preferred" },
      commands: { allow: [] },
      requests: { permissions: "host", forms: "refuse" },
    },
  });
  // Nothing has reached the model yet. A host that is not content with this closes instead.
  for (const { requirement, source } of begun.applied) console.log(`${requirement}: ${source}`);
  await session.call("release");
  for (const prompt of prompts) {
    const { said, ending } = await session.do(prompt, Number(values.limit));
    console.log(`${said}\n[${ending}]`);
    if (ending !== "finished") process.exitCode = 1;
  }
  await session.call("close");
} catch (failure) {
  if (!(failure instanceof Failure)) throw failure;
  console.log(`${failure.message}\n[failed]`);
  process.exitCode = 1;
}
await session.gone;
