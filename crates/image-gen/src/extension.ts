// The `generate_image` tool of Pistachio: makes a picture on this computer with the image model
// chosen in Settings → Image generation. Pistachio keeps the engine's server running while the
// tool is on and writes how to reach it to server.json next to this file; each step's preview
// goes to the chat as the picture forms. In chats, settings.json says whether the tool is
// offered (read before each message); in Code sessions pi's --tools does. Pistachio writes this
// file on start; edits here are overwritten.
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, extname, isAbsolute, join, relative, resolve } from "node:path";
import { Type } from "typebox";

// What the user wrote for the model in place of a tool's own text (Settings → Tools).
function edited(name: string): { description?: string; guidelines?: string[] } {
  try {
    const file = process.env.PISTACHIO_TOOL_TEXTS;
    const text = file ? JSON.parse(readFileSync(file, "utf8"))?.[name] : undefined;
    const lines = text?.guidelines;
    return {
      description: typeof text?.description === "string" ? text.description : undefined,
      guidelines: Array.isArray(lines) && lines.every((line: unknown) => typeof line === "string") ? lines : undefined,
    };
  } catch {
    return {};
  }
}

const TOOL = "generate_image";
const DIR = process.env.PISTACHIO_IMAGES_DIR;
const CHAT = process.env.PISTACHIO_IMAGES_MODE === "chat";
// How long to wait for the engine Pistachio is starting.
const START_WAIT_MS = 90_000;
const POLL_MS = 250;
// A picture that takes longer than this is given up (the largest model on a slow computer).
const MAX_MS = 30 * 60_000;

type Status = {
  port: number;
  key: string;
  model: {
    id: string;
    name: string;
    dimensions: Record<string, [number, number]>;
    steps: number;
    cfg: number;
    sampler: string | null;
    flow_shift: number | null;
    preview: string;
  };
};

// Progress and the picture, for the chat: the same shape in every result.
type Details = {
  model: string;
  stage: string;
  step: number;
  total: number;
  width: number;
  height: number;
  elapsedMs: number;
  path: string | null;
  seed: number;
};

function readJson(path: string): any {
  try {
    return JSON.parse(readFileSync(path, "utf8"));
  } catch {
    return undefined;
  }
}

function chatEnabled(): boolean {
  return DIR ? readJson(join(DIR, "settings.json"))?.chat === true : false;
}

function serverStatus(): Status | undefined {
  const status = DIR ? readJson(join(DIR, "server.json")) : undefined;
  return status && typeof status.port === "number" && typeof status.key === "string" ? status : undefined;
}

const sleep = (ms: number, signal?: AbortSignal) =>
  new Promise<void>((done) => {
    const timer = setTimeout(done, ms);
    signal?.addEventListener("abort", () => {
      clearTimeout(timer);
      done();
    });
  });

// The words for what the engine is doing.
function stageText(stage: string, step: number, total: number): string {
  switch (stage) {
    case "queued":
    case "waiting":
      return "Waiting for the engine…";
    case "loading":
      return "Loading the model…";
    case "preparing":
      // Also between steps: the step reached so far still stands.
      return total > 0 ? `Step ${step} of ${total}` : "Getting ready…";
    case "conditioning":
      return "Reading the prompt…";
    case "sampling":
      return total > 0 ? `Step ${step} of ${total}` : "Drawing…";
    case "vae_decode":
      return "Finishing…";
    case "encoding":
      return "Saving…";
    default:
      return "Working…";
  }
}

// A file name from the prompt's first words.
function slug(prompt: string): string {
  const words = prompt
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, " ")
    .trim()
    .split(" ")
    .slice(0, 6)
    .join("-");
  return words || "image";
}

function stamp(): string {
  const now = new Date();
  const two = (n: number) => String(n).padStart(2, "0");
  return `${now.getFullYear()}-${two(now.getMonth() + 1)}-${two(now.getDate())}-${two(now.getHours())}${two(now.getMinutes())}${two(now.getSeconds())}`;
}

// Where the picture goes: the path asked for, inside the session's folder (Code), or the images
// folder's output.
function target(params: any, cwd: string | undefined, prompt: string): string {
  const asked = typeof params.path === "string" ? params.path.trim() : "";
  if (!CHAT && asked && cwd) {
    let path = resolve(cwd, asked);
    const inside = relative(cwd, path);
    if (inside.startsWith("..") || isAbsolute(inside)) {
      throw new Error(`The picture can only be saved inside the project folder (${cwd}).`);
    }
    if (!extname(path)) path += ".png";
    return path;
  }
  return join(DIR ?? ".", "output", `${stamp()}-${slug(prompt)}.png`);
}

async function call(status: Status, method: string, path: string, body?: unknown, signal?: AbortSignal): Promise<any> {
  const response = await fetch(`http://127.0.0.1:${status.port}${path}`, {
    method,
    headers: { Authorization: `Bearer ${status.key}`, "Content-Type": "application/json" },
    body: body === undefined ? undefined : JSON.stringify(body),
    signal,
  });
  const text = await response.text();
  let json: any;
  try {
    json = JSON.parse(text);
  } catch {
    json = undefined;
  }
  if (!response.ok) {
    const message = json?.error?.message ?? json?.error ?? text;
    throw new Error(`The image engine refused the request (${response.status}): ${String(message).slice(0, 500)}`);
  }
  return json;
}

export default function (pi: any) {
  if (CHAT) {
    // Offers the tool, or takes it away, as the settings say (other tools stay as they are).
    const apply = () => {
      const others = pi.getActiveTools().filter((name: string) => name !== TOOL);
      pi.setActiveTools(chatEnabled() ? [...others, TOOL] : others);
    };
    pi.on("session_start", async () => apply());
    pi.on("before_agent_start", async () => apply());
    pi.on("tool_call", async (event: any) => {
      if (event.toolName === TOOL && !chatEnabled()) {
        return { block: true, reason: "Image generation is turned off in Pistachio's settings." };
      }
    });
  } else if (process.env.PISTACHIO_IMAGES_CODE !== undefined) {
    // Code sessions: offered only when its switch in Settings → Tools is on (pi would offer
    // every extension's tool otherwise).
    const on = process.env.PISTACHIO_IMAGES_CODE === "on";
    pi.on("session_start", async () => {
      const others = pi.getActiveTools().filter((name: string) => name !== TOOL);
      pi.setActiveTools(on ? [...others, TOOL] : others);
    });
    pi.on("tool_call", async (event: any) => {
      if (event.toolName === TOOL && !on) {
        return { block: true, reason: "Image generation is turned off for Code in Pistachio's settings." };
      }
    });
  }

  const properties: Record<string, unknown> = {
    prompt: Type.String({
      description:
        "What to draw, in English: the subject, then style, setting, lighting and composition. Write any text to appear in the picture in quotes.",
    }),
    shape: Type.Optional(
      Type.Union([Type.Literal("square"), Type.Literal("portrait"), Type.Literal("landscape")], {
        description: "The picture's shape (default square).",
      }),
    ),
  };
  if (!CHAT) {
    properties.path = Type.Optional(
      Type.String({
        description:
          "Where to save the PNG, relative to the project folder (like assets/hero.png). Leave it out to keep the picture outside the project.",
      }),
    );
  }

  pi.registerTool({
    name: TOOL,
    label: "Generate image",
    description:
      edited(TOOL).description ??
      "Make a picture from a text prompt with an image model on this computer, and save it as a PNG. " +
        "The user sees it appear in the conversation. It takes seconds to minutes, depending on the model " +
        "and the computer. Use it when the user asks for a picture, illustration, icon, photo or artwork.",
    promptSnippet: "Make pictures from a prompt on this computer",
    promptGuidelines: edited(TOOL).guidelines ?? [
      "Use generate_image when the user asks for a picture; describe it in a detailed English prompt.",
      "After generate_image, don't describe the picture back in detail: the user already sees it.",
    ],
    parameters: Type.Object(properties),
    async execute(_id: string, params: any, signal: AbortSignal | undefined, onUpdate: any, ctx: any) {
      const prompt = String(params.prompt ?? "").trim();
      if (!prompt) throw new Error("The prompt is empty.");
      const shape = ["square", "portrait", "landscape"].includes(params.shape) ? params.shape : "square";
      const seed = Math.floor(Math.random() * 2_147_483_647);
      const started = Date.now();
      const details: Details = {
        model: "",
        stage: "starting",
        step: 0,
        total: 0,
        width: 0,
        height: 0,
        elapsedMs: 0,
        path: null,
        seed,
      };
      const update = (text: string, image?: string) => {
        details.elapsedMs = Date.now() - started;
        const content: any[] = [{ type: "text", text }];
        if (image) content.push({ type: "image", data: image, mimeType: "image/png" });
        onUpdate?.({ content, details: { ...details } });
      };

      // The engine Pistachio keeps running; it may still be starting.
      let status = serverStatus();
      if (!status) {
        update("Starting the image engine…");
        const until = Date.now() + START_WAIT_MS;
        while (!status && Date.now() < until && !signal?.aborted) {
          await sleep(500, signal);
          status = serverStatus();
        }
      }
      if (signal?.aborted) throw new Error("Cancelled.");
      if (!status) {
        throw new Error(
          "No image model is ready. The user can download one in Pistachio's Settings → Image generation " +
            "(the engine starts once a model is there and the tool is on). Tell the user; don't retry.",
        );
      }
      const [width, height] = status.model.dimensions[shape] ?? status.model.dimensions.square;
      details.model = status.model.name;
      details.width = width;
      details.height = height;
      const out = target(params, ctx?.cwd, prompt);

      const sample: any = {
        sample_steps: status.model.steps,
        guidance: { txt_cfg: status.model.cfg },
      };
      if (status.model.sampler) sample.sample_method = status.model.sampler;
      if (status.model.flow_shift != null) sample.flow_shift = status.model.flow_shift;
      const job = await call(
        status,
        "POST",
        "/sdcpp/v1/img_gen",
        {
          prompt,
          width,
          height,
          seed,
          batch_count: 1,
          sample_params: sample,
          preview: status.model.preview,
          preview_interval: 1,
          output_format: "png",
        },
        signal,
      );
      const id = job?.id;
      if (typeof id !== "string") throw new Error("The image engine did not start the job.");

      let shown = "";
      try {
        while (true) {
          if (signal?.aborted) throw new Error("Cancelled.");
          if (Date.now() - started > MAX_MS) throw new Error("The picture took too long (over 30 minutes).");
          const state = await call(status, "GET", `/sdcpp/v1/jobs/${encodeURIComponent(id)}`, undefined, signal);
          if (state?.status === "completed") {
            const data = state?.result?.images?.[0]?.b64_json;
            if (typeof data !== "string") throw new Error("The image engine returned no picture.");
            mkdirSync(dirname(out), { recursive: true });
            writeFileSync(out, Buffer.from(data, "base64"));
            details.stage = "done";
            details.step = details.total;
            details.path = out;
            details.elapsedMs = Date.now() - started;
            const seconds = Math.round(details.elapsedMs / 1000);
            const content: any[] = [
              {
                type: "text",
                text: `Saved a ${width} × ${height} picture to ${out} (${details.model}, seed ${seed}, ${seconds} s). The user sees it in the conversation.`,
              },
            ];
            // Models that read images get to see what they made.
            if (Array.isArray(ctx?.model?.input) && ctx.model.input.includes("image")) {
              content.push({ type: "image", data, mimeType: "image/png" });
            }
            return { content, details: { ...details } };
          }
          if (state?.status === "failed") {
            const error = state?.error?.message ?? state?.error ?? "unknown error";
            throw new Error(`The image engine failed: ${String(typeof error === "string" ? error : JSON.stringify(error)).slice(0, 800)}`);
          }
          if (state?.status === "cancelled") throw new Error("Cancelled.");
          const progress = state?.progress ?? {};
          details.stage = String(progress.stage ?? state?.status ?? "queued");
          if (details.stage === "preparing" && details.total > 0) {
            // Between steps: still drawing.
            details.stage = "sampling";
          }
          if (details.stage === "sampling" && progress.unit === "steps") {
            details.step = Number(progress.completed ?? 0);
            details.total = Number(progress.total ?? status.model.steps);
          }
          const preview = state?.preview?.b64_json;
          const key = preview ? `${state.preview.pass}:${state.preview.step}` : "";
          const fresh = typeof preview === "string" && key !== shown;
          if (fresh) shown = key;
          update(stageText(details.stage, details.step, details.total), fresh ? preview : undefined);
          await sleep(POLL_MS, signal);
        }
      } catch (error) {
        if (signal?.aborted) {
          // Stops the engine too; the picture is dropped.
          await call(status, "POST", `/sdcpp/v1/jobs/${encodeURIComponent(id)}/cancel`).catch(() => {});
          throw new Error("Cancelled.");
        }
        throw error;
      }
    },
  });
}
