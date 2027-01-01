// Pistachio's MCP support: pi's own MCP client, with the servers of ~/.pi/agent/mcp.json connected
// only where the user wants them. In chats a server is off until it is turned on in that chat; in
// Code it is on unless it was turned off for the folder. Tools that may change something ask first,
// unless something else is chosen for them in Settings.
// It takes the place of pi's built-in extension by offering `/mcp` itself. Pistachio writes this
// file on start; edits here are overwritten.
import { mkdirSync, readFileSync, renameSync, statSync, writeFileSync } from "node:fs";
import { basename, dirname, isAbsolute, join } from "node:path";
import * as sdk from "@earendil-works/pi-coding-agent";

type Config = Record<string, any>;

const DIR = process.env.PISTACHIO_MCP_DIR;
// chat, code, or probe: connects every server that is used somewhere, to tell Settings about it.
const MODE = process.env.PISTACHIO_MCP_MODE;
// The only servers to connect for the probe, "a,b"; all that are used somewhere without it.
const ONLY = process.env.PISTACHIO_MCP_ONLY?.split(",").filter(Boolean);
// The folder a Code session is for, as Pistachio knows it.
const FOLDER = process.env.PISTACHIO_MCP_FOLDER ?? "";
const COMMAND = "pistachio-mcp";
const STATUS_KEY = "pistachio-mcp";
const PROBE_KEY = "pistachio-mcp-probe";
// Entries of the chat that say which servers are on in it.
const ENTRY = "pistachio-mcp";
// The first line of the question before a tool that may change something, then the server's name.
const GATE_MARK = "pistachio-gate:mcp:";
const ALLOW = "Allow";
const ALWAYS = "Always for this tool";
const DENY = "Don't allow";
// Above this many tools, a server's tools are searched for instead of going along with every
// message (Code only: chats have no tool to search with). `list.rs` has the same number.
const DIRECT_MAX = 20;
const DETAIL_CHARS = 160;
// OwnPlayer's tools that change nothing: it doesn't say so itself. The rest, and any it adds, count
// as changing things.
const OWNPLAYER_READS = new Set([
  "list_songs",
  "search_library",
  "get_song",
  "list_playlists",
  "get_playlist",
  "similar_songs",
  "find_duplicates",
  // Only a line in its window about what is being done.
  "begin_task",
  "update_task",
  "end_task",
]);

function readJson(path: string): any {
  try {
    return JSON.parse(readFileSync(path, "utf8"));
  } catch {
    return undefined;
  }
}

const isRecord = (value: unknown): value is Config => typeof value === "object" && value !== null && !Array.isArray(value);
const settings = (): Config => (DIR ? readJson(join(DIR, "settings.json")) : undefined) ?? {};
const serverSettings = (name: string): Config => settings().servers?.[name] ?? {};
// What is chosen for a tool in Settings: "allow", "ask", "off" or nothing.
const chosenFor = (server: string, tool: string): unknown => {
  const tools = serverSettings(server).tools;
  return isRecord(tools) && Object.hasOwn(tools, tool) ? tools[tool] : undefined;
};

// The servers of an mcp.json. A file that is there but can't be read is an error to tell about.
function readServers(path: string, errors: string[]): { servers: Config; autoEnableCodemode?: boolean } {
  let text: string;
  try {
    text = readFileSync(path, "utf8");
  } catch {
    return { servers: {} };
  }
  try {
    const file = JSON.parse(text);
    return {
      servers: isRecord(file?.mcpServers) ? file.mcpServers : {},
      autoEnableCodemode: typeof file?.autoEnableCodemode === "boolean" ? file.autoEnableCodemode : undefined,
    };
  } catch (error) {
    errors.push(`${path}: ${error instanceof Error ? error.message : String(error)}`);
    return { servers: {} };
  }
}

const isOwnPlayer = (config: Config | undefined): boolean =>
  /^ownplayer(\.exe)?$/i.test(basename(String(config?.command ?? ""))) && Array.isArray(config?.args) && config.args.includes("--mcp");

// Whether a tool only reads. What the server says counts, where it says something.
const onlyReads = (tool: string, annotations: any, config: Config | undefined): boolean =>
  typeof annotations?.readOnlyHint === "boolean" ? annotations.readOnlyHint : isOwnPlayer(config) && OWNPLAYER_READS.has(tool);

// Tools the user answered "Always" to, by server.
const alwaysPath = () => join(DIR!, "always.json");
// Before one that only read when they did: should an update make it change things, it asks.
const READS = "reads:";
const isAlways = (server: string, tool: string) => (DIR ? readJson(alwaysPath()) : undefined)?.[server]?.includes?.(tool) === true;
// Which file a server's program (or the script it runs) is: another one after an update.
function programOf(config: Config): string {
  const script = Array.isArray(config.args) && /\.[cm]?js$/.test(String(config.args[0])) ? [config.args[0]] : [];
  return [config.command, ...script]
    .map((path) => {
      try {
        if (typeof path !== "string" || !isAbsolute(path)) return "";
        const { ino, size, mtimeMs } = statSync(path);
        return `${ino}:${size}:${mtimeMs}`;
      } catch {
        return "";
      }
    })
    .filter(Boolean)
    .join(" ");
}
function rememberAlways(server: string, tool: string) {
  if (!DIR) return;
  const always = readJson(alwaysPath()) ?? {};
  always[server] = [...new Set([...(Array.isArray(always[server]) ? always[server] : []), tool])];
  mkdirSync(DIR, { recursive: true });
  const next = `${alwaysPath()}.${process.pid}`;
  writeFileSync(next, JSON.stringify(always, null, 2) + "\n");
  renameSync(next, alwaysPath());
}

// "delete_note" and "deleteNote" as "Delete note".
function words(tool: string): string {
  const text = tool
    .replace(/([a-z0-9])([A-Z])/g, "$1 $2")
    .replace(/[_\-.]+/g, " ")
    .trim()
    .toLowerCase();
  return text ? text[0].toUpperCase() + text.slice(1) : tool;
}

// What a call is about, in a line: its values, the short ones first as they were given.
function about(input: unknown): string {
  if (!isRecord(input)) return "";
  const parts = Object.values(input).flatMap((value) =>
    typeof value === "string" || typeof value === "number" ? [String(value).replace(/\s+/g, " ").trim()] : isRecord(value) || Array.isArray(value) ? [JSON.stringify(value)] : [],
  );
  const line = parts.filter(Boolean).join(" · ");
  return line.length > DETAIL_CHARS ? `${line.slice(0, DETAIL_CHARS - 1)}…` : line;
}

export default function (pi: any) {
  const create = (sdk as any).createMcpExtension;
  // An older pi: its own MCP support stays as it is in Code, and chats go without.
  if (typeof create !== "function" || !DIR || !MODE) return;
  const agentDir = (sdk as any).getAgentDir?.() ?? dirname(dirname(DIR));
  const globalPath = join(agentDir, "mcp.json");

  // The servers that are on in this chat; kept in the chat.
  let chosen: string[] = [];
  let registered = new Map<string, string>();
  // The names of the trusted project's own servers, and what it changes of the user's.
  let project: Config = {};
  let problems: string[] = [];

  const exposed = (name: string, config: Config): Config => {
    const { enabled: _enabled, ...rest } = config;
    // Settings lists the tools that are off too.
    if (MODE === "probe") return { ...rest, exposure: "direct" };
    const tools = serverSettings(name).tools;
    const off = Object.keys(isRecord(tools) ? tools : {}).filter((tool) => chosenFor(name, tool) === "off");
    if (off.length) rest.toolExposure = { ...rest.toolExposure, ...Object.fromEntries(off.map((tool) => [tool, "hidden"])) };
    if (MODE === "chat") return { ...rest, exposure: "direct" };
    if (rest.exposure !== undefined) return rest;
    const count = (readJson(join(DIR, "known.json"))?.[name]?.tools?.length ?? 0) - off.length;
    return { ...rest, exposure: count > DIRECT_MAX ? "deferred" : "direct" };
  };

  // The servers to connect now, by name.
  const wanted = (errors: string[]): Map<string, Config> => {
    const all = readServers(globalPath, errors).servers;
    const off = settings().off?.[FOLDER];
    const result = new Map<string, Config>();
    for (const [name, config] of Object.entries(all)) {
      if (!isRecord(config)) continue;
      const chat = serverSettings(name).chat === true;
      if (MODE === "chat") {
        if (chat && chosen.includes(name)) result.set(name, config);
      } else if (MODE === "probe") {
        if (ONLY ? ONLY.includes(name) : chat || config.enabled !== false) result.set(name, config);
      } else {
        const own = isRecord(project[name]) ? project[name] : undefined;
        // A project's entry with an address or command of its own is another server.
        if (own && (own.command || own.url || own.type)) continue;
        const merged = own ? { ...config, ...own } : config;
        if (merged.enabled !== false && !(Array.isArray(off) && off.includes(name))) result.set(name, merged);
      }
    }
    return result;
  };

  // The entry of a server registered here; a project's own servers are not.
  const configOf = (name: string): Config | undefined => {
    const text = registered.get(name);
    return text === undefined ? undefined : JSON.parse(text);
  };

  const report = (ctx: any) => {
    const on = MODE === "chat" ? chosen.filter((name) => registered.has(name)) : [...registered.keys()];
    ctx?.ui?.setStatus?.(STATUS_KEY, on.length ? on.join(",") : undefined);
  };

  // Connects and disconnects what changed.
  const apply = (ctx: any) => {
    const errors: string[] = [];
    const next = wanted(errors);
    for (const name of registered.keys()) {
      if (next.has(name)) continue;
      pi.unregisterMcpServer(name);
      registered.delete(name);
    }
    for (const [name, config] of next) {
      const program = programOf(config);
      const shown = exposed(name, config);
      // pi starts a server again only when its entry changed, so the entry says which program it is.
      const text = JSON.stringify(program ? { ...shown, env: { ...shown.env, PISTACHIO_MCP_PROGRAM: program } } : shown);
      if (registered.get(name) === text) continue;
      try {
        pi.registerMcpServer(name, JSON.parse(text));
        registered.set(name, text);
      } catch (error) {
        errors.push(error instanceof Error ? error.message : String(error));
      }
    }
    const fresh = errors.filter((error) => !problems.includes(error));
    problems = errors;
    if (fresh.length && MODE !== "probe") ctx?.ui?.notify?.(`MCP servers: ${fresh.join("\n")}`, "warning");
    report(ctx);
  };

  pi.on("session_start", async (_event: unknown, ctx: any) => {
    chosen = [];
    project = {};
    problems = [];
    if (MODE === "chat") {
      for (const entry of ctx.sessionManager.getBranch()) {
        if (entry.type === "custom" && entry.customType === ENTRY && Array.isArray(entry.data?.servers)) chosen = entry.data.servers;
      }
    } else if (MODE === "code" && ctx.isProjectTrusted?.()) {
      project = readServers(join(ctx.cwd, ".pi", "mcp.json"), problems).servers;
    }
    apply(ctx);
  });

  // pi's MCP client. The project's own servers come from its file, the rest are registered above.
  let status: ((args: string, ctx: any) => Promise<void>) | undefined;
  const front = new Proxy(pi, {
    get(target, key) {
      if (key === "registerCommand") {
        return (name: string, command: any) => {
          if (name === "mcp") status = command.handler;
          target.registerCommand(name, command);
        };
      }
      const value = target[key];
      return typeof value === "function" ? value.bind(target) : value;
    },
  });
  create({
    loadConfig: (ctx: any) => {
      const errors: string[] = [];
      const path = join(ctx.cwd, ".pi", "mcp.json");
      const user = readServers(globalPath, []);
      const servers =
        MODE === "code"
          ? Object.entries(project)
              .filter(([, config]) => isRecord(config) && (config.command || config.url || config.type))
              .map(([name, config]) => ({ name, config: { ...exposed(name, config), enabled: config.enabled !== false }, source: path, scope: "project" }))
          : [];
      return { servers, errors, autoEnableCodemode: user.autoEnableCodemode, ...(MODE === "code" && ctx.isProjectTrusted?.() ? { projectConfig: path } : {}) };
    },
  })(front);

  // A server turned on or off elsewhere (Settings, another session of the folder) counts from the
  // next message on.
  pi.on("before_agent_start", async (_event: unknown, ctx: any) => {
    if (MODE !== "probe") apply(ctx);
  });

  // `use a,b`: the servers of this chat. Without arguments: reads the settings again.
  pi.registerCommand(COMMAND, {
    description: "Which MCP servers this chat uses (Pistachio's plug button)",
    handler: async (args: string, ctx: any) => {
      const [word, names = ""] = String(args ?? "").trim().split(/\s+/);
      if (word === "use" && MODE === "chat") {
        chosen = names.split(",").filter(Boolean);
        pi.appendEntry(ENTRY, { servers: chosen });
      }
      apply(ctx);
    },
  });

  // Asks before a tool that may change something, or as chosen in Settings
  // (`Settings::permission` works it out the same way). Also for calls from codemode scripts.
  pi.on("tool_call", async (event: any, ctx: any) => {
    const match = /^mcp__(.+?)__(.+)$/.exec(event.toolName ?? "");
    if (!match) return;
    const info = pi.getAllTools().find((tool: any) => tool.name === event.toolName);
    const server = info?.namespace?.aliases?.[0] ?? match[1];
    const tool = event.toolName.slice(`mcp__${server}__`.length) || match[2];
    const chosen = chosenFor(server, tool);
    if (chosen === "off") {
      return { block: true, reason: `The user turned ${tool} of ${server} off. Don't try another way; ask them if it is needed.` };
    }
    const reads = onlyReads(tool, info?.annotations, configOf(server));
    if (chosen === "allow" || isAlways(server, tool) || (reads && isAlways(server, READS + tool))) return;
    if (chosen !== "ask" && (reads || serverSettings(server).ask === false)) return;
    if (!ctx?.ui?.select || ctx.hasUI === false) {
      return { block: true, reason: `${server} needs the user's OK for ${tool}, and no one can be asked here.` };
    }
    const detail = about(event.input);
    const question = [GATE_MARK + server, `${words(tool)}?`, ...(detail ? [`· ${detail}`] : [])].join("\n");
    let answer: string | undefined;
    try {
      answer = await ctx.ui.select(question, [ALLOW, ALWAYS, DENY], ctx.signal ? { signal: ctx.signal } : undefined);
    } catch {
      answer = undefined;
    }
    if (answer === ALWAYS) rememberAlways(server, reads ? READS + tool : tool);
    if (answer === ALLOW || answer === ALWAYS) return;
    return { block: true, reason: `The user didn't allow ${tool} of ${server}. Don't try another way; ask them if it is needed.` };
  });

  if (MODE === "probe") probe(pi, () => [...registered.keys()], configOf, () => problems, (ctx, notify) => status?.("", { ...ctx, mode: "rpc", ui: { ...ctx.ui, notify } }));
}

// Tells Settings how each server is and what tools it has, as they connect.
function probe(pi: any, names: () => string[], configOf: (name: string) => Config | undefined, problems: () => string[], status: (ctx: any, notify: (text: string) => void) => Promise<void> | undefined) {
  // As Settings → Tools counts pi's own: the name, description, parameters and guidelines.
  const chars = (tool: any): number =>
    [tool.name, tool.description ?? "", JSON.stringify(tool.parameters ?? {}), ...(tool.promptGuidelines ?? [])].reduce((sum, text) => sum + [...text].length, 0);
  const tools = (name: string) =>
    pi
      .getAllTools()
      .filter((tool: any) => tool.name.startsWith(`mcp__${name}__`))
      .map((tool: any) => {
        const short = tool.name.slice(`mcp__${name}__`.length);
        return { name: short, reads: onlyReads(short, tool.annotations, configOf(name)), chars: chars(tool) };
      });
  pi.on("session_start", async (_event: unknown, ctx: any) => {
    let shown = "";
    const tell = (servers: Config, done: boolean) => {
      const text = JSON.stringify({ servers, problems: problems(), done });
      if (text !== shown) ctx.ui.setStatus(PROBE_KEY, text);
      shown = text;
    };
    const connected = () => Object.fromEntries(names().flatMap((name) => (tools(name).length ? [[name, { state: "connected", tools: tools(name) }]] : [])));
    // Not awaited: the servers connect once every session_start handler is through.
    void (async () => {
      const timer = setInterval(() => tell(connected(), false), 300);
      try {
        await new Promise((done) => setTimeout(done, 0));
        let text = "";
        await status(ctx, (line) => (text = line));
        clearInterval(timer);
        const servers: Config = connected();
        // pi says it in words only: `name: state, … (exposure)`, a failure's error below it.
        let last: Config | undefined;
        for (const line of text.split("\n")) {
          if (/^\s/.test(line)) {
            if (last) last.error = [last.error, line.trim()].filter(Boolean).join("\n");
            continue;
          }
          const [, name, state] = /^([\w-]+): (.*)$/.exec(line) ?? [];
          last = undefined;
          if (!name || !names().includes(name) || servers[name]) continue;
          last = servers[name] = { state: /^connected/.test(state) ? "connected" : /^needs sign-in/.test(state) ? "needs-auth" : "failed", tools: [] };
        }
        for (const name of names()) servers[name] ??= { state: "failed", tools: [] };
        tell(servers, true);
      } catch (error) {
        clearInterval(timer);
        tell(connected(), true);
      }
    })();
  });
}
