# Getting started

Connect a model and send your first message. Pistachio runs [pi](https://pi.dev), and pi needs
a model to talk to: one from an API provider, or one you host yourself. This page helps you
choose and connect one.

You need only Pistachio installed (see [Install](../index.md#install)). You don't have to install
Node.js or pi first: if pi isn't on your computer, Pistachio offers **Install pi** when it opens
and sets it up for you (see [Finding pi](../general.md#finding-pi)).

## Which way is for you?

You already use pi in the terminal
: You're done: Pistachio uses pi's own settings, so the models you have there are already in
  the model menu. Skip to [Send your first message](#send-your-first-message).

You have an API key or a subscription
: Connect an **API provider**. This gives you the most capable models and needs nothing on your
  computer. See [An API provider](#an-api-provider).

You have another computer with a graphics card, or a model server on your network
: Connect a model on **another device**. See [A model on another device](#a-model-on-another-device).

You want to run a model on this computer
: If you already run a server such as Ollama or LM Studio, **attach** to it. If not, let
  Pistachio **scan your hardware and suggest a model**, then download and run it with one click.
  See [A model on this computer](#a-model-on-this-computer).

Every way starts in the same place: the model menu in the message box, then **Add or change
models…** (or **Add models…** under [Settings → pi & models](../settings/pi-and-models.md)). It
asks whether you want a **Locally hosted model** or an **API provider model**.

## An API provider

1. Open the model menu in the message box and choose **Add or change models…**.
2. Choose **API provider model**, then your provider: Anthropic, OpenAI, Google Gemini,
   OpenRouter and the others pi supports (and TokenRouter, under **More providers**, whose
   models you then tick in a list).
3. Paste your API key. Instead of the key itself you can give `$NAME` to read it from an
   environment variable, or `!command` to have a command print it (from a password manager,
   say). Where the provider allows it, the key is checked straight away. Some providers let you
   sign in instead.
4. All the provider's models now appear in the model menu.

Keys are kept by pi on this computer. They never reach the commands the agent runs (see
[the sandbox](sandbox.md)), and they stay here when you work on an
[SSH host](ssh.md).

:::{tip}
Subscriptions that sign in rather than use a key (ChatGPT/Codex, GitHub Copilot) use pi's own
`/login`. Type `/login` in the message box; it opens in a terminal.
:::

## A model on another device

Use this when a model server runs on another machine you can reach: a desktop with a graphics
card, a home server, a machine on your VPN.

1. Open **Add or change models…** and choose **Locally hosted model**.
2. Choose **Another device**, then one of **Your devices** (your saved SSH connections, and the
   devices your servers run on), or give its address, like `192.168.1.89`.
3. Pistachio looks for Ollama, LM Studio, llama.cpp, MLX, vLLM, Jan, Docker Model Runner,
   SGLang, Lemonade and KoboldCpp on their usual ports. Any other server can be connected by its
   port or full address; Pistachio finds out whether it speaks OpenAI's, Anthropic's or
   Gemini's API.
4. Tick the models to add. Their context size, longest answer, and whether they think or see
   pictures are filled in as far as the server says, and you can change them. You can test a
   model with a short message before you add it.

:::{note}
Many servers listen only to their own computer by default. If Pistachio finds nothing, check
that the server accepts connections from other machines, and that a firewall doesn't block its
port.
:::

With no server there yet, Pistachio can set one up for you on a device you reach over SSH: open
it under **Your devices** (**Add device** saves a new one) and choose **Deploy new model**. It
works as on this computer, below, but scans that device and runs the model there. See
[pi & models](../settings/pi-and-models.md).

## A model on this computer

Choose **Locally hosted model**, then this device. There are two ways:

```{image} /_static/screenshots/models-ways-light.webp
:class: shot only-light
:alt: Attach to existing model or Deploy new model, on this device
```

```{image} /_static/screenshots/models-ways-dark.webp
:class: shot only-dark
:alt: Attach to existing model or Deploy new model, on this device
```

### Attach to an existing model

If you already run a model server here (Ollama, LM Studio, llama.cpp and the others listed
above), choose **Attach to existing model**. Pistachio finds the servers that answer on their
usual ports and lists their models; tick the ones to add.

### Let Pistachio choose and run one

If you have no server, choose **Deploy new model**. Pistachio works out which models run well on
this computer and sets one up for you.

See it in a minute:

<a class="video-card video-card-single" href="https://www.youtube.com/watch?v=qIhQeLP2MVE"><img src="https://i.ytimg.com/vi/qIhQeLP2MVE/maxresdefault.jpg" alt="Video: A model that runs on your own device, with web search" loading="lazy"><span>A model that runs on your own device, with web search (YouTube)</span></a>

1. **Scan local hardware** looks at the processor, the memory, the graphics, the free disk and
   the build tools. Nothing leaves the computer.
2. **Suggest models** offers up to four, each with the inference engine that runs it best here:
   - **Tiny**: a small model that nearly any computer runs.
   - **Fast**, **Balanced** and **Most capable**: each one slower and more capable than the
     one before.

   A tier is left out when nothing clearly better than Tiny runs fast enough for it.

   ```{image} /_static/screenshots/models-deploy-light.webp
   :class: shot only-light
   :alt: The hardware this computer has and the models suggested for it
   ```

   ```{image} /_static/screenshots/models-deploy-dark.webp
   :class: shot only-dark
   :alt: The hardware this computer has and the models suggested for it
   ```

3. Open a suggestion with the arrow along its bottom to see why it fits: its context, whether it
   thinks or sees pictures, the engine and the quantization, the memory it takes and how fast it
   runs here.

   ```{image} /_static/screenshots/models-suggestion-light.webp
   :class: shot only-light
   :alt: A suggested model opened: its engine, quantization, memory, speed, context and thinking
   ```

   ```{image} /_static/screenshots/models-suggestion-dark.webp
   :class: shot only-dark
   :alt: A suggested model opened: its engine, quantization, memory, speed, context and thinking
   ```

4. **Download and run** says how much it downloads. Pressing it lists every file, with its size
   and license, and asks first. While it downloads you see the progress, the speed and the time
   left; the × beside the bar stops it.

When it's done, the model is in the model menu like any other. It starts when a chat sends to it
(the message box says so while it loads) and stops when Pistachio quits. You can start, stop or
remove it under [Settings → pi & models](../settings/pi-and-models.md#connected-models).

:::{tip}
A smaller model answers faster; a larger one handles harder tasks and longer instructions
better. Agents send long instructions with every message, so speed matters more than in a plain
chat. You can add more than one and switch in the model menu.
:::

## Send your first message

1. Press ⌘1 (Ctrl+1 on Linux and Windows) for **Chat**.
2. Pick your model in the model menu in the message box. If the model thinks, the thinking level
   next to it sets how hard (Shift+Tab cycles it).
3. Type a question and press Enter.

The answer streams in. To make this model the one every new session starts with, set it under
**Startup model** in [Settings → pi & models](../settings/pi-and-models.md#startup-model); pi in
the terminal uses it too.

**Next:** [Chat vs Code](chat-vs-code.md) explains the two modes, and what each one can do.
