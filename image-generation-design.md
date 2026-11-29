# Image generation: design draft

A new Settings page, **Image generation**, offers four local models, from one that runs on any
laptop to one that needs a large machine. A new tool, `generate_image`, is off by default and
lets the model make pictures. While a picture is being made, the chat shows it forming.

Status of each fact below: **measured** (run on this Mac), **documented** (stable-diffusion.cpp's
docs or source at release `master-1154-3d0df00`, 2026-11-28), or **to verify** (needs a run on
that hardware before we ship).

## Engine

[stable-diffusion.cpp](https://github.com/leejet/stable-diffusion.cpp), MIT. It is one engine for
every tier, the same shape as llama.cpp in local models: a pinned release archive plus pinned
model files, each checked against its SHA-256.

We run `sd-server`, not `sd-cli`, and keep it loaded between pictures. Loading the model is most of
the time: 9 s of the 17 s total in the CPU benchmark (**measured**). The server's API covers what
the tool needs (**documented**, `examples/server/api.md`):

- `POST /sdcpp/v1/img_gen` starts a job.
- `GET /sdcpp/v1/jobs/{id}` returns its stage (`conditioning`, `sampling`, `vae_decode`…),
  step / total steps and the latest **preview frame as a PNG**.
- `POST /sdcpp/v1/jobs/{id}/cancel` stops it.

Previews use `preview: "proj"`, a projection of the latent onto RGB that costs almost nothing. It
is built in for every tier below: SD 2.x, FLUX.1 VAE (Z-Image), FLUX.2 VAE (klein) and Wan 2.1 VAE
(Qwen-Image) (**documented**, `src/dgl/ops/preview.cpp`). Tier 1 can use `"tae"` instead (TAESD,
sharper previews), since TAESD is downloaded anyway.

### Builds per platform

| Computer | Build (release asset) | Download | Notes |
|---|---|---|---|
| Mac, Apple silicon, macOS 26+ | `bin-Darwin-macOS-26.7.2-arm64.zip` (Metal) | 39 MB | Universal binary; `minos 26.0` (**documented**, from the binary) |
| Mac, macOS 14–15 | none | — | Prebuilt needs macOS 26. Build from source, or ship our own build (see Decisions) |
| Mac, Intel, macOS 26 | same zip (it has an x86_64 slice) | 39 MB | Tier 1 only, CPU. **To verify** |
| Windows x64, NVIDIA, driver ≥ 525 | `win-cuda12-x64.zip` + `cudart-sd-bin-win-cu12-x64.zip` | 428 + 563 MB | Same driver rule as local models (`Hardware::cuda_runs`) |
| Windows x64, AMD or Intel graphics card | `win-vulkan-x64.zip` | 31 MB | Not the ROCm zip: it fails to start without the ROCm SDK on `PATH` (**documented**, troubleshooting) |
| Windows x64, no graphics card | `win-cpu-x64.zip` | 19 MB | Picks a CPU kernel at run time, from SSE4.2 up to AVX-512, so old CPUs work (**documented**, from the archive) |
| Windows on ARM | none | — | Not offered at first |
| Linux x64, Ubuntu 26.04 or glibc ≥ 2.43 | `Linux-Ubuntu-26.04-x86_64-vulkan.zip`, or the CPU zip | 44 / 30 MB | Needs glibc 2.43 (**documented**, from the binaries). No CUDA build for Linux: NVIDIA uses Vulkan |
| Linux x64, older glibc (22.04, 24.04…) | none that runs | — | Build from source (cmake, c++, Vulkan headers), or ship our own build |
| Linux ARM | none | — | Build from source |

Pick the build the way local models does: NVIDIA with a new enough driver gets CUDA, other
graphics cards get Vulkan, and otherwise the CPU. One change: a computer whose only graphics are
integrated (Intel UHD/Iris, AMD Radeon 780M/890M) should start on the CPU. Someone reported SD 1.5
coming out blurry on a Radeon 890M with Vulkan. **To verify** on such a laptop.

### Settings shared by every tier

- **Memory placement:** leave `--auto-fit` at its default (`on`). It places each part of the model
  on the GPU or in RAM to fit the free memory. The docs' examples pass `--offload-to-cpu`, but that
  sets `--params-backend`, which turns auto-fit off. On a Mac (unified memory) offloading gains
  nothing. (**Documented**, `docs/guides/backend.md`.) That it fits on 8 GB cards is **to verify**.
- **Flash attention:** `--flash-attn auto` (the default).
- **Threads:** unset (the engine picks the cores).
- **Black or white images** (a numerical overflow on some backends): if the result is uniform,
  retry once with `--linear-scale 0.0078125 --attn-scale 0.0078125` (**documented**,
  troubleshooting).
- **Seed:** random unless the model asks for one; it goes into the result so a picture can be
  made again.

## The four tiers

Each tier's files are listed with size and SHA-256 (Hugging Face LFS oid) at the pinned revision.
None are gated, so no Hugging Face account is needed.

### 1. Tiny: SD-Turbo (512 × 512)

For any computer, including CPU only. Licence: **Stability AI Community License**. It is free for
individuals and organisations under US $1M yearly revenue; we must show the licence before
download.

| File | Repo @ revision | Size | SHA-256 |
|---|---|---|---|
| `sd_turbo.safetensors` | `stabilityai/sd-turbo` @ `b261bac6fd2cf515557d5d0707481eafa0485ec2` | 5.21 GB | `3f067a1b943cf162f2b8f8588f6cf5824bd5b4c7d1d88d87164b9ca123616549` |
| `diffusion_pytorch_model.safetensors` (TAESD) | `madebyollin/taesd` @ `614f76814bbe30edbe2e627ace1c2234c81a2c0e` | 9.8 MB | `db169d69145ec4ff064e49d99c95fa05d3eb04ee453de35824a6d0f325513549` |

Settings (**measured**): `-m sd_turbo.safetensors --taesd <taesd> --type q8_0 --cfg-scale 1.0
--steps 1 -W 512 -H 512` (default sampler, euler_a); preview `tae`. `--type q8_0` holds the weights
in 8 bits: the picture was identical and memory roughly halves.

Times on an M3 Pro, 18 GB (**measured**):

| | Making the image | Turning it into pixels | Total, incl. loading |
|---|---|---|---|
| GPU (Metal), 1 step + TAESD | 0.5 s | 0.9 s | ~9 s |
| CPU only, 4 threads, 1 step + TAESD | 5.3 s | 1.7 s | 17 s |

An older laptop is guessed at 30–60 s on the CPU (**to verify**). Weaknesses (**measured**): 512 px
only, odd anatomy, and at 4 steps it drew two foxes and a smudge like a watermark. One step
looked better.

Possible saving: `gpustack/stable-diffusion-v2-1-turbo-GGUF`, Q8_0 at 2.32 GB instead of 5.21 GB.
Whether it loads in this engine version is **to verify**.

### 2. Fast: FLUX.2 [klein] 4B (1024 × 1024)

Licence: **Apache 2.0**. A big step up from tier 1: text in pictures, prompt following.

| File | Repo @ revision | Size | SHA-256 |
|---|---|---|---|
| `flux-2-klein-4b-Q4_0.gguf` | `leejet/FLUX.2-klein-4B-GGUF` @ `3b1f5a9dc3abb32238b053aeb3d823c30afdacbd` | 2.46 GB | `d1023499ef3f2f82ff7c50e6778495195c1b6cc34835741778868428111f9ff4` |
| `Qwen3-4B-Q4_K_M.gguf` (text encoder) | `unsloth/Qwen3-4B-GGUF` @ `22c9fc8a8c7700b76a1789366280a6a5a1ad1120` | 2.50 GB | `f6f851777709861056efcdad3af01da38b31223a3ba26e61a4f8bf3a2195813a` |
| `split_files/vae/flux2-vae.safetensors` | `Comfy-Org/Flux-2-Klein-4B` @ `5b3abca5c0dc1ecd4eaf3340868d09063fc1c965` | 336 MB | `868fe7b343cc8f3a19dbcfcafbc3d5f888802be3f89bd81b65b3621a066ce8f3` |

Total 5.3 GB. Settings (**documented**, `docs/models/flux2.md`): `--diffusion-model <klein>
--llm <qwen3> --vae <vae> --cfg-scale 1.0 --steps 4 --sampling-method euler -W 1024 -H 1024`;
preview `proj`.

The VAE comes from Comfy-Org because `black-forest-labs/FLUX.2-dev`, where the docs link it, is
gated. Published times: about 11 s at 512 px on an M3 Pro and 30–40 s at 1024 px on an M1 Max,
both with another engine (mflux). For this engine they are **to verify**. Estimated needs: 16 GB on
a Mac, or a 6–8 GB graphics card plus 16 GB RAM.

### 3. Balanced: Z-Image-Turbo 6B (1024 × 1024)

Licence: **Apache 2.0**. Better photo realism and text than klein 4B, at about twice the time.

| File | Repo @ revision | Size | SHA-256 |
|---|---|---|---|
| `z_image_turbo-Q4_K.gguf` | `leejet/Z-Image-Turbo-GGUF` @ `c61c0e422dc8b541b7548cf33a4ef8302b0f8085` | 3.86 GB | `14b375ab4f226bc5378f68f37e899ef3c2242b8541e61e2bc1aff40976086fbd` |
| `Qwen3-4B-Instruct-2507-Q4_K_M.gguf` (text encoder) | `unsloth/Qwen3-4B-Instruct-2507-GGUF` @ `a06e946bb6b655725eafa393f4a9745d460374c9` | 2.50 GB | `3605803b982cb64aead44f6c1b2ae36e3acdb41d8e46c8a94c6533bc4c67e597` |
| `split_files/vae/ae.safetensors` | `Comfy-Org/Z-Image-Turbo` @ `6fc90a3b1b653e935a0d175e260736de25b84df5` | 335 MB | `afc8e28272cd15db3919bacdb6918ce9c1ed22e96cb12c4d5ed0fba823529e38` |

Total 6.7 GB. Settings (**documented**, `docs/models/z_image.md`): `--diffusion-model <z-image>
--llm <qwen3-2507> --vae <ae> --cfg-scale 1.0 --steps 8 -W 1024 -H 1024`; preview `proj`.

Note the text encoder is *Qwen3-4B-Instruct-2507*, not tier 2's Qwen3-4B, so they can't share it.
The VAE comes from Comfy-Org because `FLUX.1-schnell` is gated. Estimated needs: 16 GB on a Mac
(24 GB comfortable), or an 8 GB graphics card plus 16 GB RAM. **To verify.**

### 4. Most capable: Qwen-Image-2512 20B + Lightning (1328 × 1328)

Licence: **Apache 2.0** (model and Lightning LoRA). The best open model for text, layout and
detail that runs locally. It is slow and large.

| File | Repo @ revision | Size | SHA-256 |
|---|---|---|---|
| `qwen-image-2512-Q4_K_S.gguf` | `unsloth/Qwen-Image-2512-GGUF` @ `899597deea5b6e8593a021684b4571e06b59ebea` | 12.32 GB | `d0599c73ce5ac83458497d3758596e6d7ca2a83203fea034de2b65e52dfd8d33` |
| `Qwen-Image-2512-Lightning-8steps-V1.0-bf16.safetensors` (LoRA) | `lightx2v/Qwen-Image-2512-Lightning` @ `4609161e308ce82018a42c2a0c9b107e865bb751` | 850 MB | `b48fb1a8edd939354579c1cf0b403c92f28879b32dddbaaa91b9d424bfc72081` |
| `Qwen2.5-VL-7B-Instruct-Q4_K_M.gguf` (text encoder) | `unsloth/Qwen2.5-VL-7B-Instruct-GGUF` @ `68bb8bc4b7df5289c143aaec0ab477a7d4051aab` | 4.68 GB | `d16776dcd9a28d42758c2958ed3a752aabf20a305252cd64ff2be72b4a78c503` |
| `split_files/vae/qwen_image_vae.safetensors` | `Comfy-Org/Qwen-Image` @ `1f12b17be14c89b026c51a91d67c32f84bb047bc` | 254 MB | `a70580f0213e67967ee9c95f05bb400e8fb08307e017a924bf3441223e023d1f` |

Total 18.1 GB. Settings: `--diffusion-model <qwen-image> --llm <qwen2.5-vl> --vae <vae>
--lora-model-dir <dir>`, with `<lora:Qwen-Image-2512-Lightning-8steps-V1.0-bf16:1>` appended to the
prompt, then `--cfg-scale 1.0 --steps 8 --sampling-method euler --flow-shift 3 -W 1328 -H 1328`;
preview `proj`.

The engine's docs cover Qwen-Image (v1) with `--cfg-scale 2.5 --sampling-method euler
--flow-shift 3` and LoRAs in general. Three things are **to verify**: that 2512 loads (same
architecture), that this LoRA applies, and that `--flow-shift 3` suits Lightning. Without the LoRA
it still works at about 20 steps and cfg 2.5, roughly 2.5× slower. Estimated needs: 32 GB on a Mac,
or a 12–16 GB graphics card plus 32 GB RAM.

Why not the others:

- **Qwen-Image 2.1** (Sept 2026): Qwen research licence.
- **FLUX.3 [klein]**: gated, FLUX Kommunity licence.
- **FLUX.2 [klein] 9B**: non-commercial, gated.
- **MiniT2I**: 100 steps.
- **Iris-3B**: newer and less known; worth a look later.

### Which tier this computer gets

| | Offered when | Suggested when |
|---|---|---|
| 1 Tiny | always (≥ 8 GB RAM) | nothing better fits |
| 2 Fast | ≥ 16 GB unified, or GPU ≥ 6 GB + 16 GB RAM | Mac 16 GB; GPU 6–8 GB |
| 3 Balanced | ≥ 16 GB unified, or GPU ≥ 8 GB + 16 GB RAM | Mac 24–32 GB; GPU 8–12 GB |
| 4 Most capable | ≥ 32 GB unified, or GPU ≥ 12 GB + 32 GB RAM | Mac ≥ 48 GB; GPU ≥ 16 GB |

On a computer without a graphics card, tiers 2–4 would still run on the CPU in minutes; show them
as "very slow here" rather than hiding them. These floors are estimates from file sizes, to be
tightened by measuring on 8 GB and 16 GB machines.

## In the app

### Settings → Image generation

Built like Speech to text: a row per model with name, maker, size, licence, a speed and quality
note, and Download / Use / Remove. Unlike speech, it adds the computer fit from local models: the
suggested one is marked, and ones that don't fit are dimmed with the reason. The first download
also fetches the engine for this computer. Files go to `~/.pi/agent/pistachio/images/`
(`engines/`, `models/<id>/`), using `model_store` (pinned revision, SHA-256, resumable).

### The tool

`generate_image`, a Pistachio extension like `python` and `monitor`:

- **Parameters:** `prompt`; `shape` (square, portrait, landscape); in Code sessions, an optional
  `path` to save to.
- **Off by default.** It gets a switch in Settings → Tools in both Chat and Code.
- **Turning it on with no model installed** opens a dialog: "No image model yet. Pistachio suggests
  *Fast: FLUX.2 [klein] 4B* (5.3 GB) for this computer." The buttons are **Download** and **See all
  models** (opens Settings → Image generation).
- **Runs:** the extension starts `sd-server` on a free localhost port with an API key, keeps it for
  a few idle minutes, submits the job and polls it about 4 times a second. Each poll goes out as a
  partial tool result with step, total and the preview PNG. Stop in the chat cancels the job.
- **Result:** the PNG is saved (chats: the session's folder; Code: `path`, checked like `write`
  under the sandbox). The model gets back the path, size, seed and time.

### How it looks while running

Instead of the usual tool row, a picture card at chat width shows:

- the preview sharpening at each step;
- under it a thin progress bar with "Reading the prompt… / Step 3 of 8 · 12 s / Finishing…",
  following the server's stages;
- a Stop button.

When done, the card shows the final image, which opens in the existing viewer.

One app change is needed for this: the transcript keeps only text from partial tool results
(`crates/transcript/src/reducer.rs:241`). It must keep the latest image too.

## Decisions for you

1. **Chat, Code or both?** I'd offer it in both, with a separate switch in each.
2. **Should the model see the picture it made?** Only a model that can read images can. It costs
   tokens, but lets the model check and retry. I'd send it when the model reads images.
3. **macOS 14–15 and most Linux.** The prebuilt engines need macOS 26 or glibc 2.43. Options:
   - (a) build the engine in our CI for older systems and pin our own release (recommended);
   - (b) build on the user's computer, like local models' specialised engines;
   - (c) not supported there at first.
4. **Tier 1's licence.** It is the only one that isn't Apache 2.0. There is no Apache-licensed
   alternative this small that the engine runs.

## What still needs a real run

Each item below is **to verify**:

- Tiers 2–4 on a 16 GB Mac and on an 8 GB NVIDIA card: time, peak memory, and whether auto-fit
  fits them.
- Tier 1 on an older laptop's CPU and on integrated graphics (Vulkan).
- The Windows CPU, Vulkan and CUDA builds.
- Qwen-Image-2512 with the Lightning LoRA.
- Previews through `sd-server` for each tier.
