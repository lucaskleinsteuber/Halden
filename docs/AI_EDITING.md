# Editing with models, and people

Halden can edit photos with models and find the people in them. It never says "AI" in the
app's own words: these are editing tools. The original of a photo never changes: every edit is
a **version** next to it, and every version file says in its metadata that it was edited with
AI (IPTC `DigitalSourceType` = `compositeWithTrainedAlgorithmicMedia`, which Apple, Google and
others read). A screenshot of a version loses that mark, as with any metadata.

## What there is

| Tool | Where it runs | Model |
|---|---|---|
| Remove background | iPhone (Apple's own, nothing to install) or server | BiRefNet lite (MIT) |
| Erase what is painted over | server | LaMa (Apache-2.0) |
| Describe a change ("make her dress yellow") | server | Qwen Image 2.1 (Qwen Research License) or your own |
| Faces and people | server | YuNet + SFace (MIT, Apache-2.0), built in |

On the iPhone: a photo › the wand (Retouch) › Background, Erase, Describe, Versions.
Albums › People, Albums › Media Types › Edited with AI.

## Models

Halden ships no big model. Settings › Photo Editing Models (owners) or `halden ai status` show
the server's memory and graphics card and rate every suggested model as fits, slow, too slow
or too big. Install one there or with `sudo halden ai install <id>`; every file is checked
against its SHA-256 and a broken-off download goes on where it stopped. The face model fetches
itself the first time.

Your own model: `sudo halden ai add --task prompt --name "My model" --format gguf --url
https://… --file text-encoder=https://… --file vision=https://… --file decoder=https://…`,
then `sudo halden ai use custom-my-model`. Halden prescribes nothing: any model
stable-diffusion.cpp can run works for describing changes, any ONNX cut-out or inpainting
model with the same inputs for the others.

### Describing changes: which model for which computer

Editing by text needs a big model. The suggestions, by the computer's memory:

| Memory | Suggestion | Download |
|---|---|---|
| 8 GB | Qwen Image 2.1 Turbo Q2 (rough, slow) | 7.2 GB |
| 16 GB | Qwen Image 2.1 Turbo Q4 | 11.1 GB |
| 24 GB | Qwen Image 2.1 Turbo Q6 | 16.8 GB |
| 32 GB | Qwen Image 2.1 Q8 (30 steps) | 18.2 GB |
| 64 GB | Qwen Image 2.1 full precision | 32.5 GB |

On a small processor without a graphics card (4 threads or fewer, e.g. a Celeron) a single
edit would take hours; these models are rated "too slow" there and can't be installed from
the app. Turbo models need 8 steps, the full ones 30; with a graphics card an edit takes
seconds to a minute. Measured on a Mac with 16 GB (Apple graphics, the 16 GB suggestion): about
11 minutes, with memory at its limit.

The model works on about one megapixel. Halden carries only what it really changed back into
the photo at full size, so the rest stays exactly as sharp as it was; a painted area limits
the change to that part. When the whole picture changed (a new style), the result is taken as
it is, scaled up. Transparent results (ask for "an RGBA image with transparency") stay PNGs.

## How it runs on the server

- **ONNX Runtime** (Microsoft's build 1.31.1, glibc 2.28+) for the small models, loaded when a
  model first runs, from `/usr/local/lib/halden` (release package, Docker image and
  `halden update` put it there).
- **halden-imagegen**, stable-diffusion.cpp (MIT) built for every processor variant, in
  `/usr/local/lib/halden/imagegen`, run as a process of its own at the lowest priority (a
  model running out of memory takes only that process down). `ai.imagegen` points to your own
  build, e.g. one for your graphics card.
- One editing task at a time, in the background, surviving restarts. Between tasks the server
  looks for faces in photos it hasn't looked at yet.
- Settings: `ai.enabled`, `ai.faces`, `ai.models_dir`, `ai.{background,erase,prompt,faces}_model`,
  `ai.threads` (0: half the processor), `ai.prompt_timeout_minutes`, `ai.imagegen`.

## Faces

YuNet looks at each photo twice (a small copy for big faces, a bigger one in 640-pixel tiles
for small faces in groups) and turns it on its side when nothing shows. Detections whose eyes,
nose and mouth don't sit like a face's are dropped. SFace describes each face (aligned by its
five landmarks); a new face joins the person whose faces it resembles most, or two alike faces
without a person become a new one. What you set by hand (a name, "this is not X", merging, a
face marked by hand) always wins over the automatic grouping.

On 14 test photos Halden found 66 faces where Apple Vision found 48, including faces under a
hat with a cloth over the mouth and eleven painted ones in a 17th-century group portrait; a few
patterns (leaves, a carving) were taken for faces too (`Local/benchmarks/faces/RESULTS.md`).
