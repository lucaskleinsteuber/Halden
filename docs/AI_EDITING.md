# Cut-outs, people and search

Halden never says "AI" in the app's own words. The original of a photo never changes: removing
the background makes a **version** next to it, and every version file says in its metadata that
it was edited with AI (IPTC `DigitalSourceType` = `compositeWithTrainedAlgorithmicMedia`, which
Apple, Google and others read). A screenshot of a version loses that mark, as with any metadata.

## What there is

| Tool | Where it runs | Model |
|---|---|---|
| Remove background | iPhone | Apple's own, nothing to install |
| Faces and people | server | YuNet + SFace (MIT, Apache-2.0), built in |
| Search in plain words | server | SigLIP 2 B/32 or CLIP B/32 |
| Text in photos | server | PP-OCRv5 (Apache-2.0), built in |

On the iPhone: a photo › the wand (Retouch) › Background, Versions. Albums › People, Albums ›
Media Types › Edited with AI.

Halden 0.3 also erased painted areas and changed photos by text on the server. That was removed
in 0.4.0; versions made then stay. `halden ai status` names model folders that are no longer
used, and you can delete them.

## Models

Settings › Faces and Search (owners) or `halden ai status` show the server's memory and whether
each suggested model fits. Install one there or with `sudo halden ai install <id>`; every file
is checked against its SHA-256 and a broken-off download goes on where it stopped. The face and
text models fetch themselves the first time.

## How it runs on the server

- **ONNX Runtime** (Microsoft's build 1.31.1, glibc 2.28+), loaded when a model first runs, from
  `/usr/local/lib/halden` (release package, Docker image and `halden update` put it there).
- One background loop at the lowest priority looks at photos it hasn't looked at yet.
- Settings: `ai.enabled`, `ai.faces`, `ai.search`, `ai.text`, `ai.models_dir`,
  `ai.{faces,search,text}_model`, `ai.threads` (0: half the processor), `ai.search_keep_loaded`.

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
