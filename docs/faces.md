# Faces

LightCraft reads the face names other apps (Lightroom, digiKam…) write into your photos, shows them in the loupe
(boxes you can switch off, resize and remove; the loupe toolbar, beside the face-boxes button, says who is in the photo: the names left to right, each once,
then how many faces are not named, and a click on that text shows or hides the boxes) and groups photos by person in the People view. This page is about the
*models* that find and recognise faces by themselves.

## Nothing is bundled; every model is an opt-in download

No model weights are part of LightCraft. Each one is a file you choose to get, from **Settings ▸ Faces**:

- **Face detection:** [YuNet](https://github.com/opencv/opencv_zoo/tree/main/models/face_detection_yunet) (232 KB, MIT).
  It runs in LightCraft's own code, with no extra runtime. It was trained on the WIDER FACE dataset; an MIT licence on
  weights does not settle that dataset's terms, so this is flagged for the maintainer. It finds faces; it does not
  identify anyone. **Photo ▸ Metadata ▸ Detect Faces** offers the download the first time you use it.
- **Face recognition models** are large (AuraFace is 261 MB), and their licences and training data deserve a decision by
  the person installing them. Everything works without one: names from XMP, the People view, the face boxes.
- **Recognition runs in LightCraft's own pure-Rust CPU interpreter**, shared with the detector. Dense
  convolutions use bounded im2col and single-thread float32 GEMM (ndarray 0.17.2 / matrixmultiply 0.3.11, MIT or Apache-2.0, default/BLAS/threading features disabled);
  depthwise convolutions use row-wise Rust loops. There is no nested thread pool. No C or assembly is compiled by
  this dependency path. Desktop and CLI builds always include recognition (there is no separate cargo feature for it). The browser retains its existing model-install/background-scan restrictions.

### Supported graphs and limits

The pinned SFace 2021dec and AuraFace v1 files both use ONNX opset 11. Their combined operators are **Conv** (including
SFace's depthwise groups), **BatchNormalization**, **PRelu**, **Add**, **Sub**, **Mul**, **Dropout** (inference identity),
**Flatten**, and **Gemm**. The shared engine also supports the detector's Relu, Sigmoid, MaxPool, nearest whole-number
Resize, Transpose and constant-shape Reshape, plus GlobalAveragePool and Identity. This is a limited inference engine:
other operators (including MatMul and Concat), custom domains, training graphs, unsupported attribute combinations,
external/sparse weights and non-float32 inputs/outputs fail to load with an explicit error.

Shapes and attributes are checked before installation's self-test, including all intermediates and the promised output
size. Files are limited to 512 MiB, combined weights to 64 Mi elements (256 MiB of float32), rank to eight and live tensors plus
retained convolution scratch to 512 MiB. All supplied weights and produced activations must be finite. Embeddings retain the
manifest's RGB/BGR and mean/std preprocessing, and are normalized using a bounded float64 norm to avoid float32 overflow.

The agreement figures below come from a one-off comparison against an independent ONNX reference runtime, run outside
this repository; that tooling is not part of it, so those figures cannot be reproduced from here. What the repository
does check is listed under "Agreement and regression coverage".

## Downloading a model

**Settings ▸ Faces ▸ Download** (or Photo ▸ Metadata ▸ Detect Faces, which offers it for the detector):

1. A dialog shows the model's licence, whether commercial use is allowed, what it was trained on (or that this is not
   known) and which site the file comes from. **Download stays disabled until you tick "I have read these terms and
   accept them for my own use".** Nothing is fetched before that.
2. LightCraft downloads the file from the model's own repository (GitHub for YuNet and SFace, Hugging Face for
   AuraFace), at an address pinned to a commit, over https, in pure Rust (the `lightcraft-fetch` crate: no `curl`, no
   OpenSSL). An interrupted download resumes where it stopped.
3. The file must match the model's recorded size and SHA-256, or it is thrown away. A file that matches is installed
   by itself. Nothing else is sent anywhere, and no token or account is involved.

**Open page** opens the model's own page in your browser if you would rather get the file yourself.

## Adding a model file yourself

Adding a model is how you say you want it: once it is installed it is **chosen and recognition is switched on**, with no
further step. The one question is its licence, and that comes first.

1. **Settings ▸ Faces ▸ Add a model file…**, or drop a `.onnx` file on the window.
2. LightCraft looks at the file (it never runs it at this point): it recognises models it knows by their SHA-256, and
   for any other file it reads the input and output shapes and describes what it assumed (112 × 112 aligned faces,
   RGB, `(x − 127.5) / 127.5`, one vector per face: the ArcFace convention that InsightFace models also use).
3. The same dialog shows the licence, whether commercial use is allowed and what the model was trained on, and
   **Install stays disabled until you tick the acceptance box**.
4. The model is copied into LightCraft's models folder and checked against the original by hash.

Non-commercial models (InsightFace, for example) can be added this way for your own use; LightCraft never bundles,
hosts, downloads or links them from a picker, and the dialog says so.

The newest model is the one in use. An earlier one stays installed, **Use** switches back, and each model keeps its own
cache of embeddings (`face-embeddings-<model id>.bin` in the library folder), so going back does not start over. Removing
the model in use hands over to another installed one. Results of the model that was running when you switched are
discarded, never mixed into the new one's index.

### Bring your own models: `catalog.json`

LightCraft's built-in list only holds models whose terms let the project point at them. For anything else (a stronger
recogniser whose weights are for research use, a model you trained, a mirror you trust) put a `catalog.json` in the models
folder. Each entry is a model manifest plus the address to fetch it from, and it then gets the same **Download** button as
a built-in model, with its licence notice shown before anything is fetched. LightCraft ships and links to none of them: what
the file says, and whether you may use the weights, is yours to check (the dialog shows the notice you wrote, in a warning
colour unless you marked the model `"commercial": "yes"`).

```json
{ "models": [ {
    "id": "my-recogniser", "name": "My recogniser (R50)", "version": "1", "role": "embedder",
    "url": "https://example.org/weights/recogniser.onnx",
    "sha256": "(64 lowercase hex digits)", "sizeBytes": 166000000,
    "licence": { "name": "Research use only", "commercial": "no", "notice": "Not for commercial use." },
    "provenance": "Trained on ...",
    "output": { "kind": "embedding", "dim": 512 },
    "thresholds": { "matchCosine": 0.4 },
    "speed": 1.7
} ] }
```

`speed` is optional: how many times faster the model is than a ResNet-100 (1.7 for a ResNet-50, 7 for a MobileFaceNet; see the
next section). Settings ▸ Faces shows it as "1.7× faster than a ResNet-100 model", also before the model is downloaded; leave it
out if you have not measured it and nothing is shown. `input` may be left out (112 × 112 RGB, `(x − 127.5) / 127.5`, the ArcFace convention that InsightFace-style models use); say
otherwise with `"input": {"width": 112, "height": 112, "colour": "bgr", "mean": [0,0,0], "std": [1,1,1]}`. `sha256` and
`sizeBytes` are required (a download is checked against them), the address must be `https`, and the model must give one
vector per face. A bad entry is reported in Settings ▸ Faces and skipped; the rest still load. The same file by hand
(Add a model file…) is recognised by its hash and gets the terms you wrote. Models you cannot or do not want to list can
still be added by file; non-commercial models are never offered by the built-in list.

The models folder is `<config>/models` (`%APPDATA%\LightCraft\models` on Windows, `~/Library/Application Support/LightCraft/models`
on macOS, `~/.config/lightcraft/models` on Linux), or `$LIGHTCRAFT_FACE_MODELS`. The desktop app, the CLI and the MCP
server share it.

## What is known about the models LightCraft recognises

| Model | Licence of the weights | Trained on | Notes |
| --- | --- | --- | --- |
| YuNet 2023mar (detector) | MIT | WIDER FACE | 232 KB |
| AuraFace v1 | Apache-2.0 | "a commercial dataset", undisclosed | 261 MB; the best measured on sculpted busts |
| SFace 2021dec | labelled Apache-2.0 | undocumented (the upstream repository mentions CASIA-WebFace, VGGFace2, MS1MV2) | 39 MB; two questions about commercial use are unanswered upstream |

"Commercial use allowed" in the dialog is the weights' licence; it says nothing about the training data.

## How fast are the models

The current pure-Rust runner was measured in standard release mode (no `target-cpu=native`) on Windows,
Ryzen 9 7945HX, over **40 aligned photographic crops** from `corpus/public-faces` (public-domain sources in
`SOURCES.tsv`). Each call runs on one thread. Preprocessing, inference and unit normalization are included;
model loading, photo decoding, detection and alignment are excluded.

| Model | Pure Rust / face (median) | Speed (R100 = 1×) |
| --- | ---: | ---: |
| SFace 2021dec (39 MB) | **33.82–36.29 ms** | **6.9×** |
| AuraFace v1 (261 MB) | **233.18–252.14 ms** | **1×** |

The ranges are medians from two runs (the rerun reproduced the same embedding errors).
Five faces cost about **169–181 ms with SFace**, or **1.17–1.26 s with AuraFace**, just for recognition; ten faces cost
338–363 ms / 2.33–2.52 s. Decoding, detecting and aligning the photo add to this. The background scan parallelizes photos
using its existing bounded worker pools; the recognizer never creates an inner pool. These serial estimates do not imply
whole-library throughput. Convolution dominates the profiled model time. Dense kernels lower at most 256 positions
with contiguous plane copies and explicit border masks; depthwise kernels remain direct. CPU-dispatched Rust
AVX-512 intrinsics improve supported x86 CPUs; other CPUs and wasm use the dependency's Rust fallback.
AuraFace remains a costly CPU choice (its load time is 120–172 ms).

SFace's builtin speed metadata now uses the measured 6.9× ratio. User `catalog.json` ratios remain user-provided.
Older published tables for MobileFaceNet/R50/R100 came from a different runtime and are not measurements of this runner; architecture
names alone do not guarantee the same speed, and those additional model files were not verified in this task.

### On the GPU

On a machine with a usable GPU, the whole detector and recogniser run on it through wgpu (`crates/gpu/src/faces.rs`).
The interpreter lowers the graph to a flat program for the input's shape (`crates/faces/src/net/program.rs`): each
convolution (`wgsl/faces_conv.wgsl`: an implicit matrix product that gathers the input straight into workgroup memory,
cuts K into slices when a map is small, and a direct kernel for depthwise layers) and every other operator (activations,
batch norm, PRelu, broadcasting add/sub/mul, max pooling, nearest upscaling, transposes, global pooling and the fully
connected layer, `wgsl/faces_ops.wgsl`) is a kernel, every value stays on the device between layers in reused
buffers, and a run is one upload, one submission and one read-back. Shape-only operators make no step. A model that
needs something the program cannot express runs its convolutions one by one on the GPU instead. Several faces of one
photo go together (`Embedder::embed_batch`, up to 16 per submission).

The CPU interpreter remains the reference. After a model loads, a background check (a row in the activity stack, "Checking
the GPU for faces") runs it once on the CPU and twice through the GPU on a fixed test input: the GPU is used only when
every output is within 1e-3 of the CPU's (relative to the output's largest value) **and** it was faster; until then,
and whenever the GPU is switched off (`LIGHTCRAFT_GPU=0`, `LIGHTCRAFT_GPU_BACKEND=off`, the GPU preference, or **Settings ▸
Faces ▸ Run face models on the CPU only**), missing, wrong or slower, the model runs on the CPU. The first GPU error,
or a result of the wrong size or with values that are not finite, drops it for that model. Settings ▸ Faces shows
which device each model runs on (`faces.gpu`). The weights stay on a device of the scan's own (separate from the
editor's) while the model is loaded, at most 768 MB per model.

The background scan's pace also limits the GPU: paused or light, one model run at a time and the GPU busy at most a
quarter of the time (the editor renders on the same GPU); normal, two at once and three quarters; full, as fast as it
goes.

Measured on Linux with a Radeon (Vulkan) and a 32-thread CPU, one call at a time, machine under very heavy load from
other jobs (load average 100–250, so the absolute numbers are noisy):

| Model | CPU | GPU, one layer at a time | GPU, whole network | Batch of 16, per face |
| --- | ---: | ---: | ---: | ---: |
| YuNet (640², one photo) | 58–60 ms | 85–89 ms | 21 ms | – |
| SFace 2021dec | 40–42 ms | 47–51 ms | 9.6 ms | 8.1 ms |
| AuraFace v1 | 295–308 ms | 165–172 ms | 70–73 ms | 71 ms |

`LC_FACE_MODELS=<folder> cargo test --release -p lightcraft-gpu faces::tests -- --include-ignored --nocapture` checks
agreement on the real models and every operator, and prints these timings.

### Agreement and regression coverage

The public-crop embeddings match the reference runtime's outputs:

| Model | Maximum absolute component difference | Mean absolute difference | Minimum cosine | Mean cosine |
| --- | ---: | ---: | ---: | ---: |
| SFace | 2.0266e-6 | 2.0542e-7 | 0.999999999992 | 0.999999999994 |
| AuraFace | 1.2219e-6 | 1.2725e-7 | 0.999999999990 | 0.999999999993 |

Maximum component difference relative to the largest reference component was 8.60e-6 / 7.10e-6, below 1e-3.
Twenty seeded synthetic recognition nets also agree (maximum absolute embedding difference 7.45e-7).
Unit regressions cover normalization, PReLU broadcasting, transposed Gemm/optional bias, odd grouped convolutions,
reuse of padding, retained scratch/constant-copy limits, invalid manifests, overflow, concurrent calls, and malformed/truncated/ambiguous ONNX fields.
These establish inference agreement, not face-identification accuracy or Lightroom parity.

The shared YuNet graph is also compared against the reference runtime on four synthetic pictures. It passes an absolute
1e-6 plus relative 1e-3 tolerance. The reference's sigmoid uses a clamped rational approximation; LightCraft keeps its existing
exponential sigmoid. Tiny confidence outputs differ by at most 4.47e-7 absolute (6.44% relative on the blank picture),
far below the 0.6 detection threshold. Neither pinned recognizer uses Sigmoid. No approximate activation or reduced
precision was introduced to get the speed figures.

`LC_FACE_MODELS=<folder> cargo test --release -p lightcraft-faces runtime::tests::real_models_pass_the_self_test -- --ignored --nocapture`
runs the installation checks against locally supplied, hash-recognized model files. Models/crops stay out of git.

### And how well do they recognise?

Published numbers only, each copied from the model's own page (we have not re-run them). Higher is better. They are
standard face-verification benchmarks: **IJB-C** (hard, mixed-quality photos; true-accept rate at one false accept in
10,000), **CFP-FP** (frontal against profile) and **AgeDB-30** (years apart), both in percent.

| Model | Speed (R100 = 1×) | IJB-C | CFP-FP | AgeDB-30 | Source |
| --- | --- | --- | --- | --- | --- |
| MobileFaceNet (InsightFace buffalo_s / buffalo_sc) | 7× faster | 95.02 | 98.00 | 96.58 | InsightFace model zoo |
| SFace (OpenCV Zoo) | 6.9× faster (current Rust) | not given | not given | not given | OpenCV Zoo says 0.9940 on a set it does not name |
| ResNet-50 (InsightFace buffalo_l) | 1.7× faster | 97.25 | 99.33 | 98.23 | InsightFace model zoo |
| ResNet-100 (AuraFace v1) | 1× | not given | 95.19 | 96.10 | its Hugging Face page |
| TopoFR R50 / R100 / R200 (Glint360K) | 1.7× / 1× / 0.5× | 97.27 / 97.60 / 97.84 | not given | not given | TopoFR repository |

Read with care: the sources report different sets, so the blanks are not zeros and the rows are not all on the same
yardstick. What the numbers do say: a ResNet-50 recogniser is about two points above a MobileFaceNet on IJB-C, a ResNet-100
or 200 adds only a few tenths more, and AuraFace's published CFP-FP and AgeDB-30 are below buffalo_l's ResNet-50 despite being
a ResNet-100 (so it is not the accuracy choice its size suggests). InsightFace's pretrained weights are, in its own words,
"available for non-commercial research purposes only"; TopoFR's page states no licence for its weights.

## Finding faces yourself

**Photo ▸ Metadata ▸ Detect Faces** (`faces.detect`) runs the YuNet detector on the selected photos and adds what it finds as
unnamed face boxes, in one undo step. A new run replaces earlier detections (a face found again
keeps the names it was said not to be); boxes that came from XMP, or that you drew or
named, are never touched (and a face that already has one is not boxed a second time), and no sidecar is written.
If the camera got the orientation wrong, use **Rotate Left** or **Rotate Right** before running Detect Faces.
The detector follows those turns and ignores crops and other edits. It reports boxes and landmarks in the original
EXIF-oriented photo coordinates, the same frame used by XMP regions. `apply: false` only reports.
It finds faces of about 10 pixels and up in a
640-pixel version of the photo (so very small faces in a large group photo can be missed; looking at tiles is planned).
The detector's output matches OpenCV's own YuNet on a 45-photo public-domain test set (97 of 99 faces found by both,
mean box overlap 0.97), including marble busts and paintings, with no false boxes on the landscape and architecture
photos in the set.

## Editing face boxes with the keyboard

Open a single photo and turn on **View ▸ Loupe Overlay ▸ Face Boxes**. Leave any active
crop, mask, removal or red-eye tool. Press **Tab** to focus a face box. The arrow keys move
the box in the direction you see on screen, even after rotating the photo. **Shift** with
Left or Right adjusts the right edge, and **Shift** with Up or Down adjusts the bottom edge.
Press **Enter** to name the face. Confirming with **Enter** or cancelling with **Esc**
returns focus to that box. **Delete** or **Backspace** removes the focused box.
Focus then moves to the face overlay, where pressing Delete again leaves the photo
and other boxes alone. **Tab** moves on to the next control.

Each change can be undone separately. Moving, resizing and removing boxes leave
the sidecar untouched.

## Suggesting who is in a photo

With **Recognise faces** switched on in Settings ▸ Faces and a recognition model chosen (**Use**; the switch cannot be
turned on before one is, and turns itself off when the last recogniser is removed), LightCraft works out, in
the background, what each face in your library looks like to the model, and uses the faces you have already named to
suggest names for the ones you have not:

- An unnamed face with a good match gets a dim label such as **Jane Doe?** in the loupe. Click it and the name box opens
  with the guess filled in and selected, so the first letter you type replaces it; Enter confirms it. Any other unnamed face shows **Add name** when you point at it. Clicking a name
  opens the box on it the same way. Clearing the box of a named face and pressing Enter removes the name.
  Pointing at the label of a suggested face (box or label) also shows a check to the left of the name and a circle with a slash to its right, inside the label: the check names the face with the suggestion, the circle says it is not that person (see Rejecting a name); a named face and a face with no suggestion show neither, and the corner × still removes the box in one click.
- **The name box** completes what you type from the people you have already named, in the box itself with the completed
  part selected: Backspace removes it, so a new name that begins like an existing one can still be typed. A short list of
  matching names (at most seven; names that begin with what you typed before names where a later word does) sits below,
  best match first: within each group the people the face looks most like come first, each with its similarity as a
  percentage, and the box completes to the first one (`faces.rank` gives the ranking of every named person for a face;
  it uses only what the background scan has already embedded and never embeds anything). A face the scan has not looked
  at, or recognition being off, gets the matching names alphabetically, without percentages. Up and Down walk the list, a
  click picks one. Enter saves (the listed
  name, else the text), Esc cancels and restores what was there, a click outside saves text you changed and otherwise just
  closes the box. Tab and Shift-Tab save what you typed and move to the next or previous face of the photo; they never
  confirm a suggestion you did not touch. A name that differs from an existing person only in capitalization is stored
  with that person's spelling, unless the face already has that name (so you can still correct a capitalization). A new
  name makes a new person without a question. The box is one component (`crates/ui-egui/src/widgets/name_box.rs`) the
  People view reuses.
- **Nothing is ever named for you.** A suggestion is only a label until you confirm it, and a suggestion appears only when
  the match is strong *and* clearly ahead of the next person. How strong and how far ahead follows from your own library (see
  *How strict the suggestions are*).
  Naming a face also makes it one of the faces the others are compared with, so the suggestions improve as you go.
- Faces come from the names other apps wrote into your photos (read from XMP), from Photo ▸ Metadata ▸ Detect Faces, or both. A face is
  aligned using the detector's five landmarks (eyes, nose, mouth corners) when it finds the same face, and cut out by its box
  otherwise. Each face goes through the model twice, as it is and mirrored left to right, and the two results are averaged
  (issue #1920): the same person then matches more often. On 1,800 LFW pairs with AuraFace v1, at its match bar of 0.40,
  94.3 % of a person's pairs matched instead of 93.1 % (92.9 % instead of 89.3 % for faces 37 pixels wide, 82.4 % instead
  of 76.8 % at 24 pixels), and no pair of two different people matched either way. It doubles the time the model takes per
  face. Faces scanned before this are embedded again, once, by the next scan.
- Everything stays on your computer. The embeddings (one short list of numbers per face) are cached in the library folder in
  `face-embeddings-<model id>.bin`, one file per model, so switching models back and forth does not start over; if a
  file's `<model id>@<sha256>` tag changes, the old cache is moved aside to `face-embeddings-<model id>.<hash>[.n].bin`
  rather than overwritten (nothing reads or prunes those archives yet; each is about the size of the cache it was, which can grow beyond 1 GiB). They are not part of
  the catalog and not written to XMP.

### How strict the suggestions are

A face is suggested the person it looks most like when that person's score (the mean similarity to their two closest named
faces) reaches the **bar** and is at least the **margin** ahead of the next person's. Faces of different people are far more
alike in some libraries than in others, and a right suggestion saves much more work than a wrong one costs, so both numbers are
worked out from the library: **suggestions are as loose as pays off, each extra right name costing at most 10 extra wrong ones**.
There is nothing to set. The loupe, the Unnamed faces, their stacks and the name box all go by the same setting
(`crates/engine/src/faces_setting.rs`). The faces of a stack are suggested one name together, by the mean of their scores (see
*A stack's suggestion*); the setting itself is worked out from single faces:

1. **What a setting does is measured on the named faces.** Each is hidden in turn and compared with every named face of the
   *other* photos (shots of one burst are not left out, unlike in `faces.evaluate`). With its own person among them it stands
   for an unnamed face of someone known, and gets the right name, a wrong one or none. With every face of its own person left out
   it stands for a **stranger**, and any name is wrong. A face whose person is named in one photo only cannot be found again at
   any setting, so it counts as a stranger only. This gives three rates for every pair of bar and margin: bars from 0.15 under the
   model's own to 0.35 over it, margins from 0 to 0.2, both in steps of 0.005.
2. **The known share**, the part of the unnamed faces that belongs to someone named, is estimated from how many unnamed faces
   get a suggestion: at any setting that is the share of what known faces get plus the rest of what strangers get. The share is
   the one that fits best (least squares) at 36 settings at once: margins 0.02 to 0.12 and bars from 0.10 under the model's own to
   0.15 over it.
3. **The setting** is the one with the most right names less a tenth of the wrong ones among the unnamed faces, as the rates and
   the share predict them; of equally good ones the loosest.
4. **It is never stricter than the setting at which 1 in 100 strangers gets a name** (of the settings that name at most that many,
   the one with the most right names). The known share can come out far too low, for example when most of the people in a library
   have not been named yet, and going by it alone would then suggest nearly nobody.

So suggestions are loose while many unnamed faces are of people you have named, and get stricter when mostly strangers are left.
In the libraries this was studied on, 5,120 named faces in photographs gave a bar of 0.555 and a
margin of 0.080 by point 3 (share 8.5 %), one step stricter than the limit of point 4, which makes the bar 0.550; 13,171 in
generated pictures gave 0.640 and 0.060 (share 7.5 %), well looser than the limit. Both are with SFace, whose own setting is 0.55
and 0.06.

- **Too little to measure.** With fewer than **200 named faces** of people named in at least two photos, fewer than **10 such
  people**, or fewer than **25 unnamed faces**, the model's own bar and a margin of 0.06 apply; also when known faces get names no more
  often than strangers do. On random parts of the photographs' named faces, 200 were enough to estimate the share to within 1 to
  4 points; with 100 it was off by 2 to 10.
- **The counting setting** is what the model's own bar and margin are called where something must not move with the library. More on
  a person's page goes by the model's own bar too.
- **The whole library counts**, whatever the People view shows: a folder does not change the setting.
- **When.** It is worked out in the run that puts the Unnamed faces in order, and again when named faces, rejected names, embeddings
  or the library's photos change. The loupe never starts it: until the People view (or a command) has had a run made in this
  session, it goes by the model's own setting. Another recognition model has a setting of its own.
- **`faces.suggestionSetting`** reports the bar and margin, the known share, how many right and wrong names are expected, what the
  hidden faces showed, and whether all this was worked out or is the model's own, and why.

### Magnet faces

One odd named face (somebody lying down, a face in profile, a box drawn wrong, a wrong name) can be the closest named face to
hundreds of strangers, who are then all suggested that person. Such a **magnet face** keeps its name and its place on the person's page, and is only not used for suggesting (`crates/engine/src/faces_magnets.rs`). A named face is one
when all of this holds at the *counting* setting, over the unnamed faces of the whole library:

- its person has at least **20 suggestions**;
- it is one of the person's two closest faces in at least **20 %** of them;
- that is at least **5 times an even share**, which is 2 divided by the person's number of named faces (so nobody with fewer than 10
  has a magnet);
- it is **unlike its own person**: its similarity to the mean of the person's other named faces is among the lowest **6 %** of all
  named faces in the library. In the photographs this was studied on that is a similarity of 0.40, in the generated pictures 0.46.

What is found is left out and the search is made again until it finds no more, because the next odd face often takes the place of the
first. A face that is used a lot but looks like the rest of its person is not a magnet, and neither is an odd face of a person
with few suggestions.

- **No handover.** An unnamed face whose best or second-best person relied on a magnet keeps the suggestion it had (at the shown setting,
  with every named face) if it still gets that one without the magnets, else it gets **none**. It never gets a name because a magnet
  was left out: that would be the next wrong one. The same holds for a stack, which has one suggestion for all its faces.
- **What follows them:** the Unnamed faces, their stacks, the loupe and the suggestion the name box starts with. The loupe and the name
  box go by the last finished run and start none, as for the setting. The ranking of names in the name box (`faces.rank`), a person's
  More and the shown setting itself go by every named face.
- **Nothing is stored in the library.** They are worked out in every run that puts the Unnamed faces in order. Name the face as somebody else,
  clear its name or remove its box, and the next run no longer has it.
- **`faces.magnets`** lists them, each with its person, how many suggestions the person had, in how many of them the face was among the
  two closest, how many named faces the person has, and how alike the face is to them against the limit of this library.
- **To correct them,** choose **Suspected Face Mistakes** in the filter bar's People menu (*Filtering by people*, below).

### The background scan

Turning recognition on starts a scan of the whole library, once, in the background:

- A photo that already has face boxes (from XMP, or drawn, or named) has its faces embedded.
- A photo with **no** face boxes at all is searched with the detector, and what it is sure of becomes that photo's unnamed
  face boxes (marked "Detected by YuNet", so a manual Detect Faces replaces them), embedded in the same pass. Photos are
  searched once: `face-scanned.bin` in the library folder remembers which, so a photo whose boxes you remove is not boxed
  again. These boxes are LightCraft's own bookkeeping: not an undo step, never written to a sidecar.
- **The photos you are working on go first.** The queue puts the People view's photos (the source and filters the grid shows) that
  still need searching or embedding first, those with named faces first among them; then the same order for the rest of
  the library: photos with named faces, then the others, and last the photos that only need searching. A change of source or
  filter makes the queue afresh at once, so the faces of the folder you chose appear first in a large library, and a photo a
  worker is busy with is not queued twice. `faces.index`, which embeds as many photos as fit in a time budget, takes them in the same order. Raw files are read through the camera's embedded preview (much
  faster than decoding the raw); everything else is rendered at 2048 pixels.
- **How hard it works follows what you are doing.** While there is work, an idle window updates progress about four
  times a second. If it is already drawing frames, the app calls `faces.pump` up to 20 times a second. A change of pace
  or the last worker finishing can bring the next update forward. Dragging, typing or scrolling starts no new work.
  When the pointer moves or the window is minimized, the scan runs at
  **light**, one photo at a time on two threads. Idle for three seconds, or the window still on screen but with another
  app in front (you are working elsewhere): **normal**, half of the processor's threads. Idle and looking at the progress
  (Settings ▸ Faces, or the People view): **full**, four fifths. Photos already running are never interrupted, and a
  change of pace takes effect at once.
- **Threads and photos.** Each photo in progress has a thread of its own: half the processor's threads at normal pace,
  four fifths at full, at most 24. Reading and decoding its picture runs on a pool of threads the pace sizes (two, half the
  machine, four fifths). The scan has pools of its own, not the one the loupe and exports use (which has no priorities), so
  a slider drag never queues behind a scan. Only the picture is made on that pool: a pool thread that waits for a model can
  pick up another photo's work on top of its own, and when whole photos ran there, more photos at once was no faster and the
  cores stood idle.
- **The picture.** A raw is read through its embedded preview. A picture file (JPEG, PNG, TIFF and the like) is read as it
  is, upright, 8-bit, fitted to 2048 pixels and never enlarged; it is not developed, since default settings change nothing
  in it and developing cost a trip to the GPU per photo. Anything that cannot be read that way is rendered as before.
- **The models on the GPU.** The photos that are ready for the detector at the same moment go to it in one run (up to 8),
  and so do the faces for the recogniser (those of up to 16 photos); two runs of each model may be on their way at once,
  within what the pace allows the GPU. A run costs a trip to the card and back, and photos that each made their own trips
  kept it nearly idle. On the CPU each photo runs the models itself, on its own thread.
- **Memory** limits the number of photos at once as much as the processor does: a photo in progress holds up to about
  180 MB (measured with developed pictures; peak memory grew by that much per extra worker). They may hold half of the
  memory budget (a quarter of the RAM, at most 1.5 GiB; a container's or cgroup's memory limit counts as the RAM when smaller), or an eighth of the machine's memory where that is more: the budget
  alone is four photos on any machine, however many cores and however much memory it has. A budget you set
  (`LIGHTCRAFT_MEMORY_MB`) is not exceeded. `LIGHTCRAFT_FACE_THREADS` replaces these limits with a number of your own. The app
  queues enough work to keep workers busy between updates: with its 250 ms refill interval, the limit for running and
  waiting photos together is five times the worker count plus ten. At light pace that means one running photo and up to 14
  waiting. Other callers can set `refillMs` on `faces.pump`. The default is 50 ms and the engine limits the interval to
  50–250 ms.
- **Measured** on a 32-thread desktop with 128 GB and an RTX 4090, a library of 170,000 generated pictures (about
  1 megapixel each, one or two faces), every face embedded again, headless: 42 photos a second before these changes
  (4 photos at once, 5 cores busy, at either pace); after them about 100 at normal pace (16 at once) and about 140 at full
  (24 at once, 13 cores busy). What limits it now is how fast the two models run on the GPU.
- **Earlier scan speed (a different runner).** A mixed raw and JPEG library of 184 photos (the raws read through their embedded previews, 73 photos searched
  for faces) took about 29 seconds on that machine at full pace: roughly 6 photos a second, so the first scan of 10,000 photos
  is a matter of half an hour; after that only new photos are looked at. Settings ▸ Faces shows how many are left, with a progress bar, and the activity stack shows "Finding faces" meanwhile. After you accept a model's terms
  you are returned to that tab, so the download and then the scan can be watched there; the main window has no status bar.
- Opening another library starts a fresh scan state; nothing learned about one library is used in another.

### The People view

Until recognition is set up, a line at the top says what it takes and has one button: **Set up face recognition** (no model
yet: it opens Settings ▸ Faces, where the download is) or **Turn on** (a model is installed, recognition is off: it switches it
on there and then). The loupe's name box offers the same ("Set up name suggestions…" / "Turn on name suggestions"), and so
does a person's page.

**Filtering by people.** The sidebar's **People** section lists everyone named in the library by name, with how many photos they
are in (the whole library, as Keywords counts). A click filters by that person, a second one by nobody; Ctrl/Cmd-click adds or
removes someone, and Shift-click takes everyone from the row clicked before to this one (with Ctrl/Cmd too, adding them). The filter bar's **People** menu ticks the same people and says whether a photo needs **Any of Them** or **All
of Them**. One person is `person` in `library.filter`, several are `people` (with `peopleAll`), so one person is the same
filter however they were chosen. These are the names on face boxes, never keywords: naming a face adds no keyword, and a
keyword that is someone's name (as a Lightroom catalog has for everyone named in it) is not read as one.

**Photos with someone left to name.** **Unnamed Faces** in the same menu keeps the photos with at least one face box that has
no name, alone or together with the people ticked ("Ann, with someone not named yet"). It is `unnamedFaces` in
`library.filter`, `faces:unnamed` in the search box, and the **Unnamed Faces** rule of a smart album counts them ("is greater
than 0", "is 2"). A face box drawn on a pet is not a face here, and a photo no face was found in has none: the filter does not
find photos that were never scanned.

**Photos with a named face that is probably wrong.** **Suspected Face Mistakes** in the same menu keeps the photos with a named
face that probably has the wrong name or a badly placed box, alone or together with the other filters. It is `suspectFaces` in
`library.filter`, `faces:suspect` in the search box, and the **Suspected Face Mistakes** rule of a smart album counts the suspect
faces. It finds some mistakes, not all, it cannot tell a wrong name from a bad box, and a face it shows can be right. Nothing
else in the app counts or mentions these faces.

- **What makes a face a suspect** (`SuspectReason` in `crates/catalog/src/suspects.rs`). Two things do, and a face with both is listed
  once and shows both:
  - It **attracts strangers** (*Magnet faces*, above).
  - It lies **among faces of someone else**. All faces of the library, named and unnamed, are gathered as if nobody had named them, by the rule
    and the joining bar of the *Suggested people* (below) but without their three checks, which would take out what is looked for here. In
    a group of 20 faces or more with named faces of two people or more, all named faces but those of the person with the most are
    suspects. When people tie for the most, the faces of all of them are. The reason names the person the face lies among (of a tie,
    another one of them), as they are called now, also after a rename.
- **What the second one needs:** as many named faces as the joining bar takes (200, of 10 people who are each in two photos or more), and
  a bar to be found. Without one it finds nothing, and the faces that attract strangers are all the filter shows. Unnamed faces
  are not needed: a library where everybody is named is looked through too.
- **On the photo,** while the view asks for suspects and the face boxes are shown, a suspect's box has a second, dashed frame, and its
  label has the reason on a line under the name. The tooltip has the reason in a sentence, and so has the box's accessible name.
- **After a correction.** Clearing the name, or removing or changing the box, takes the face off at once. A face named as somebody
  else, and any other change, is judged by the next run of the comparison, which starts by itself while the view or a smart album
  asks for suspects.
- **When the answer is not whole** the line above the grid says why, and so do `suspectFaces.why` and `message` in the commands'
  answers: face recognition is off, it is still going through the photos, the faces are being compared, or the comparing was
  cancelled (choosing the filter again starts it). Two runs in the background make the answer: the one that puts the Unnamed faces in
  order finds the faces that attract strangers, and the gathering of suggested people after it (the row **Looking for people to
  suggest**) finds the others. Until both are done the first ones show and the line says that more may come; cancelling either one
  counts as stopped. Until the faces were compared once the filter shows no photos, no rule about
  suspect faces holds (not "is 0" either), and the sidebar shows no number beside a smart album that asks for them.
- **Nothing is stored in the library.** What a run found is kept until the library is closed.
- **`faces.suspects`** lists the faces with their reasons.

**Folders of people.** The People section's **+**, and **New Folder…** under **Move to** in a person's menu, make a folder; a
person goes into one by dragging (someone chosen with others takes them all along) or with **Move to**, and folders go inside folders the same way. Dropping on the section's
header takes someone back to the top level. A person is in one folder at most. A click on a folder filters by anyone in it or
in the folders inside it, and its count is the photos with any of them, each once. The filter holds the people who were in
the folder at the click, so it does not follow people moved in or out later, nor does a preset saved from it. Deleting a
folder moves what is in it one level up. The catalog keeps folders with the ids of the people in them
(`Catalog::person_folders`), so a renamed person stays where they are, and someone whose last face is gone is in their folder
again when the name is used again. Each change is one undo step. In a merge the person who stays keeps their folder, and takes
the other's when they are in none. Commands: `people.folders`, `people.createFolder`, `people.renameFolder`,
`people.deleteFolder`, `people.moveFolder`, `people.moveToFolder`.

**People have an id.** Naming a face makes a person, or uses the one who has the name (compared trimmed and ignoring
capitalization). The catalog keeps them in a people table, an id and a name each, and a named face carries its person's
id beside the name (`crates/catalog/src/people.rs`).

- An id is never given to anyone else. A person whose last face is gone stays in the table, unseen, and is the same
  person again when a face gets their name.
- The catalog itself keeps id and name in step, whichever way a face comes in: a command, an import, an undo, or the
  journal read at start. Code that names a face only sets the name, and the name decides: an id that comes with someone
  else's name is replaced.
- A person's name has one spelling, on every face. Naming a face "ANN" when Ann has other faces in the library makes it
  one of "Ann"; when it is their only face there, the person is spelled "ANN" from then on.
- Files know names only. A name read from a sidecar or a photo is mapped to the person who has it, and what LightCraft
  writes to files says nothing of people, as before.
- What a face rejected and who is in a folder of people are ids too. A name nobody has at the moment makes a person without
  faces, whom nobody sees, so the rejection or the place in the folder holds when a face gets that name. Combining two people
  moves both to the one who stays, in the same undo step, and the catalog drops a rejection of the person the face is named as.
- Opening a library from before (catalog format 28 or older) makes one person for each distinct name, spelled as the
  People view showed them, also for rejected names and names in folders. Nothing looks different, but an older version can't open the library any more. A damaged
  library whose ids and names do not match is put right when it is opened. A rejection of, or a place in a folder for, a
  person the damage took away can't be told any more: it is taken out, and the app's log says so.
- While the upgrade of an older library can't be written (a full disk), most changes are saved in the old format's log. A
  change to a photo with a rejection, or to a folder with someone in it, waits for the upgrade: it is tried again, and the
  save fails with the reason when it can't be written.
- Every command that takes a person's `name` takes their `personId` in its place (in `library.filter` and a smart album's
  `rules`: `personId` for `person`, `personIds` for `people`, and a number as the value of a `person` rule; in the commands
  of folders of people: `personIds` for `names`). An id nobody has is an error, and so are a name and an id together. The
  answers that name a person have their `personId` too.
- The People view, a person's page, the name boxes, the sidebar and the dialogs hold the person's id too
  (`crates/ui-egui/src/held_person.rs`). An open page, the faces selected on it, the way back to it and a box or dialog that
  is open stay with the person through a rename, by whichever command, and show the new name, also after Undo and Redo. In a
  combine a page of the person who goes becomes the page of the one who stays, and Undo of the combine takes it back; a page
  that was the staying person's all along stays theirs. Only a typed name is looked up by its text: one that somebody has
  means that person, with their spelling. Opening another library closes the page and forgets the way back.

**Faces are compared by person, not by name.** Suggestions, stacks, the order of the Unnamed faces, the cards, a person's page and
More all go by the id, and an answer looks the name up as it is written. So a rename and its undo leave nothing to compare again: the order
stands and shows the new name at once, and a page's More, also the one kept in its file, is still complete. Only when the new name is
that of a person remembered without faces do the faces go over to that person, which is compared as a naming is; a combine
moves faces too.

**Filters, smart albums and filter presets mean the person, not the name** (`crates/catalog/src/person_ref.rs`): after a rename
they find the same photos and show the new name, and after a combine they are for the person who stays. The combine is one undo
step, presets included.

- This holds where one exact person is meant: the person filter (one or several) and the smart-album rule **People is**. A rule
  on a part of a name (contains, starts with…) and `person:` or a plain word in the search box compare the text, so a rename can
  take photos out of them. **People is** therefore compares the whole name, not one level of a name written `Family|Ann`.
- A name nobody has is kept as it was typed and finds nothing, until someone gets the name; from then on it is that person. (In
  a smart album it is a person without faces, whom no list shows.)
- Opening a library from before carries its smart albums and presets over by name.
- When a damaged library has lost the person a smart album asks for, the album asks for a stand-in without faces ("Person 5")
  from then on, and the repair notice names the album. So it finds nobody for that condition until its rules are edited: it
  does not start to show every photo.
- Filter presets lie outside the catalog, in the library's `prefs.json`, and are written there by name: a file from before, or
  put beside another catalog, means whoever has those names there. A rename writes them again once it is saved itself.
- An answer with a filter in it has the names as they are now and the ids beside them (`personId`, `personIds`; `personId` in a
  **People is** rule), and can be sent back as it is: a name and an id that agree are taken together here.

**The People view's photos.** The People view works from the photos the grid shows: the source chosen in the sidebar (a
folder includes its subfolders), every filter (the filter bar, the search and the person filter, which selects photos with
that person named in them), the photos a held view holds, and a collapsed stack with all its photos. Photos only browsed in a
Local folder and deleted photos are left out. In the engine the definition is `Session::people_view_photos`. Everything
the view lists comes from them, through commands that take `scope: "view"` (without a scope they cover the whole
library, as `faces.evaluate` does):

- The Named People cards come from `faces.people`: each card counts the photos among those that the person is in and shows
  their largest face among them, most photos first, then by name. It also reports `hidden`, how many faces (named or
  unnamed) are in library photos the source and filters leave out. The header names the source as the grid does.
  The **Sort** menu in the header (left of the count) shows the cards **Most photos first** or **By name** (A to Z,
  ignoring capitals, as the sidebar's People lists them). The choice is saved with the window's settings. Commands:
  `people.sort {by?: "photos" | "name"}` (without `by` it switches between the two), and `faces.people` takes the same
  `sort`.
- The Unnamed faces come from `faces.unnamed`: the unnamed faces in those photos, with `total` counted there, and the stacks of them (*Stacks of the same person*).
- A person's page comes from `faces.person`: their confirmed faces in those photos, and More from those photos too.
- The background scan does those photos first (see *The background scan*).
- Suggestions, the name box's ranking and More's scores always compare against every named face in the library, so a
  person named only in another folder is still suggested here.

An empty view says why. With no faces in the library at all: **No people yet** and where people come from. Else the source
and filters leave none: **No people in these photos**, how many faces they hide (`hidden`), and then the filter chips,
removable, with Clear all.

Changing the source or any filter starts the faces afresh: the selection, the faces rejected in place and an open name box
are cleared, and the Unnamed faces are sorted afresh; an open person's page stays open. An edit that takes photos out of the
view is narrower: only those photos' faces leave the selection, the faces rejected in place and an open name box. Opening the
People view again sorts the Unnamed faces afresh too.
Refresh View, and turning Hold View Until Refreshed on or off, ask the Unnamed faces and an open person's page again, as they
ask the cards, so what a held view lets go of leaves them too; the tiles on screen keep their places.

Below the cards come the **Suggested people**, when there are any (a section of their own below), and then the **Unnamed faces**: every
other face nobody has named in those photos, as cropped pictures. With recognition running, the faces the
named ones recognise come first, the most confident suggestion first (different names mixed, ties by photo and then by
face), each carrying its suggested name on its name strip (faces that are virtually certain to be one
person are a stack with one suggestion, among them by its score); then the **stacks** without a suggestion (below), the biggest first; then the other faces
nothing is suggested for, faces that look alike next to each other (put in order by looking at every pair, for up to the first
1,500 of them); then the faces not embedded yet, in photo order. Every embedded unnamed face is scored against the named people for this order, not only the
ones listed, on a thread of its own, never on the window's (see *The cost of the order* below). Every tile has that strip under its picture, always
shown: the suggested name followed by a question mark (**Jane Doe?**), or a lone **?** when there is no suggestion. Faces are
named in place: click a strip and the shared name box opens on that tile (a suggestion is filled in and selected, so the
first letter you type replaces it); Tab and Shift-Tab move the box to the next and previous tile without confirming
untouched suggestions. Point at a tile with a suggestion and a check and an up arrow appear on the picture: the check
confirms the face as its suggestion (when the tile is selected, every selected face that has a suggestion, each as its own),
and the up arrow confirms every suggestion from the first tile through this one, each face as its own suggested name
(skipping faces without one); each is one undo step, and a tile without a suggestion shows neither. A tile outside the
selection is acted on alone and the selection stays. Click a picture to select it (Shift-click selects a range, **Select all** takes every one listed;
Esc with no box open clears the selection), double-click to open the photo. With faces selected, the box on a selected
tile acts on all of them: type a name and Enter names every selected face, and Enter on an untouched box gives each
selected face its own suggestion and leaves selected faces without one alone. A box on a tile outside the selection
names that face only and leaves the selection as it is. Each is one undo step. Selecting names nothing; there is no
naming bar above the faces.

**The row you clicked in stays; the rest is sorted again.** The list is asked for again after every naming and, while the scan
learns more faces, every ten seconds at most, and the suggestions change as faces are named. A new list that comes without a
click (the scan found faces, an undo) moves nothing on the screen: the faces whose tiles are at least partly in view keep their
places and their order, the same number of faces as before stays above them, and every other place, above and below, is filled
from the new order. **The next face moves into the place under the pointer.** When one face leaves (its suggestion ticked, a name
typed, its box removed, a stack named), the face right after it in the list shown takes its place at once, the faces after it in
that row each move one place along, and the row's last place takes the face after them, even when that face was below the
window. Once the engine has the new order (after the matching that the naming starts, not with every part of it), every other row
on the screen is sorted again by it, above and below; the rows above hold as many tiles as before, so the row you clicked in stays
where it is and the face you are looking at next is still under the pointer. When several faces leave at once (**↑** all above, a
selection named or deleted), the whole list is sorted again: no one face is expected to move into one place.
The view holds still meanwhile: near the end of the list a row that empties leaves room below the last tile instead of pulling the
view down (the room goes as you scroll up), and a new row of person cards above the faces (a name nobody had) scrolls the view by
its height. Only the last face of the list leaves an empty place. **Undo** puts the face back in the place it left, before the
face that took that place, when that face is still in view; the faces after it move one place on, and the view holds the same way. A
face whose suggested name was rejected stays a **?** in place. A face the scan finds takes its sorted place out of sight, never
inside the faces in view. Scrolling does not re-sort; what scrolls into view has already been put in its place. The subtitle
under **Unnamed faces** names only the order the list really is in: the likeliest names first when any face has a suggestion,
look-alikes next to each other when some faces have none, and (when there are any) what a tile with a number is. A stack
counts as one tile: it takes one place, so when faces on screen become a stack the stack takes the place of the first of them
and the tiles after it move up; a stack that grows, or whose most typical face changes, keeps its place (a stack is told apart
by the faces it holds); when a stack is named the tiles after it move up one place.

#### Suggested people

A person in many photos whom nobody has named is many stacks and single faces. **Suggested people** gathers them: between the Named
People and the Unnamed faces, one card for each group of at least 20 unnamed faces that seem to be one person, the biggest first. The
card shows the most typical face and how many faces it holds. A click on **Name…** under it (or Tab to it and Enter) opens the
shared name box, and the name goes to all its faces in one undo step: a new name makes a person, an existing one adds the faces to
that person. The cards take three rows at most; **Show all** opens the rest in place, **Show fewer** closes them.

A face is in one place only: a face on a card is not among the Unnamed faces, and is there again when the card goes. The cards follow the
source and filters of the view. While you work and while the scan finds faces they keep their places by the rules of the Unnamed
faces: the next card moves into the place of the one you named. Nothing of them is stored, and they change no face's suggestion.

Only faces that are shown without a suggestion are gathered; stacks and faces with one stay in the Unnamed faces. How clear a face is
plays no part. This is how the groups come about, each step in a module of its own:

- *The gathering* (`crates/engine/src/faces_gather.rs`). The stacks, the biggest first, and then the single faces each join the group they
  are closest to, when more than half of the pairs of their faces with the group's are at least as alike as the **joining bar**; else
  they begin a group of their own. Groups never join each other, so a chain of look-alikes, each like the next, never makes one
  group of two people.
- *The joining bar* (`crates/engine/src/faces_joining.rs`) comes from the library. All its faces, the named ones among the unnamed as if
  nobody had named them, are gathered at each of a row of bars. In the groups of 20 faces or more, the named faces tell how many are
  of someone else than the group's main person. The bar is the lowest one at which that is at most 1 in 100 of them, there and at
  every higher bar. It is worked out from the whole library, whatever the view shows. The groups at that bar also tell which named faces
  lie among somebody else's: *Suspected Face Mistakes* reads them off, so nothing is gathered twice.
- *Three checks* (`crates/engine/src/faces_checks.rs`) of each group of 20 or more, in this order. A face stays only while more than half of
  its pairs with the rest of the group reach the joining bar; this is repeated until none leaves. A group is held back when the
  faces' own suggestions name two or more people, each for at least 2 faces and for at least 5 % of the faces that have one. A face
  whose own suggestion is someone else than the group's most suggested person leaves. The suggestions here are those at the model's
  own bar and margin, not at the setting they are shown at, which is why a face without a visible one can have one. A group that
  still has 20 faces is a card; all other faces stay in the Unnamed faces.

It takes as many named faces as the setting of the suggestions does (at least 200, of 10 people who are each in two photos or
more). With fewer there are no cards, and the view says why. It also says so when the named faces give no bar to go by: none of the bars mixes
few enough people, or fewer than 100 named faces are in groups of 20.

The gathering starts when the order of the Unnamed faces is complete, on a thread of its own, so the tiles don't wait for it. The row
**Looking for people to suggest** in the activity stack shows how far it is and can cancel it. The view says that it is still looking, and
after a cancel that it stopped, with **Look again**. Until the groups are there their faces are among the Unnamed faces.

For agents: `faces.suggestedPeople {scope?, wait?, restart?}` gives the same groups without a window (`people`, each with `count` and
`faces`, the most typical first; `joiningBar`; `why` there are none; `gathering`, `complete` and `stopped`). `faces.nameFaces` with the
faces of one and a name is what a card does. `faces.unnamed` leaves those faces out, counts them in `inSuggestedPeople`, and
gives the groups along with the list, both of one moment, with `suggestedPeople: true`.

#### Stacks of the same person

A person who appears in hundreds of photos but matches nobody named yet would be hundreds of near-identical tiles in a row,
and, past the first 1,500 faces without a suggestion, would never be put next to their look-alikes at all. So **faces that are
virtually certain to be the same person are one tile** with a count on it (a **512** badge at the
bottom left of the picture), shown by the face most typical of them (the one closest to the average of the faces). The stacks
without a suggestion come after the faces with one, the biggest first, then the single faces in look-alike order, then the faces
not embedded. (A person nobody has named who is in dozens of photos is a card above the Unnamed faces: *Suggested people*.)
**Stacks first.** The **Stacks first** switch at the top right of Unnamed faces, next to Select all, puts every stack before any
single face, with or without a suggestion, so you can work through all the stacks before the single pictures: the biggest first,
stacks of the same size by the score of their suggestion, the best first, and stacks without a suggestion after those with one.
Then come the single faces in the usual order (suggested by score, then look-alikes, then the faces not embedded). The stacks fill
the 3,000-entry list first, so no stack is cut while single faces are listed. The switch starts off and is remembered between
sessions (in your preferences); turning it on or off sorts the list afresh, which may move tiles and closes open stacks, and afterwards the tiles on
screen keep their places as usual. The subtitle says when stacks come first. For agents: `faces.unnamed` takes `stacksFirst: true`
and says `stacksFirst` in its answer; the window's switch is the UI command `people.stacksFirst` (`{on?}`, without `on` it flips).
A closed stack is a face tile: its name strip reads **?**; typing a name on it (or picking one) names every face in it, as one undo
step (`faces.nameFaces` with its faces), and the stack leaves the grid. The cross on a closed stack rejects its suggestion for
every face; on a stack **without a suggestion** (or once it was rejected) it **removes the face boxes of all its faces**, in one undo
step, and a message says how many: things that are no faces at all are often alike enough to stack. Such a stack has no tick. The
Delete key on it removes nothing and says why, since it acts on a whole selection, which may hold many faces nobody looked at. A screen reader hears **Stack of 512 faces**. **Selecting:** a stack is the faces it holds. A click on a stack's picture selects all its faces (a second click deselects them all, and Shift-click takes in the faces of every stack in the range); **Select all** takes every face of the list, those in stacks too. A stack is selected when all its faces are, and the same goes for a face of an open stack: a click on it selects or deselects the whole stack. An action on a selection that holds a stack, such as typing a name, acts on all its faces in one undo step; the Delete key on such a selection never removes the boxes of a closed stack without a suggestion (it removes those of the single faces and of open stacks, and rejects the names of faces that have one, and says why when it leaves a closed stack out). **Opening a stack:** a click on its count opens it in
place (a click on the count again closes it). The stack's own tile is then its **first face**, with the same count (which closes the
stack), and the other faces follow it in the grid, the most typical first, on a tinted background: a stack of N faces is N
tiles, never N + 1. **Every face of an open stack, the first one too, is a tile like any single face, and behaves as if the
pictures were not stacked at all:** its tick (when a suggestion is shown) names that face as the suggestion, its up arrow names
the suggested faces through it, its cross rejects the suggestion shown for that face alone, or, when it shows none, removes that
face's box (one undo step), its name strip opens the name box for that face, and Delete acts on the selected faces. There is
nothing extra on these tiles, no take-out button: a face that was given a name or rejected the stack's name leaves the stack,
which keeps its place, and a stack left with one face is no stack. While a stack is open its faces keep the order they had, and
faces that join it come last, so accepting one moves the next one under the pointer and nothing else. Each face of an open stack shows the stack's suggestion (**Agne?**),
and a **?** only once the suggestion was rejected in this visit; a stack without a suggestion shows the **?** it always did.
Delete on a selected open stack removes all its face boxes in one undo step (the faces are on screen, as the selected single faces
are); on a closed stack it removes nothing, and says so in a message (open the stack first). The grid is one cell per tile
and, after the first face of an open stack, one per other face of it: opening or closing moves only the tiles after the
stack's first face, never one before it or that tile, and the tiles on screen are kept as described above, with an open stack
counted as one tile. An open stack stays open until the view is left or the source or a filter changes.
Stacks are not stored:
a stack is the result of stacking the unnamed faces as they are now, and becomes a person only by being named, as any face does.

*A stack's suggestion.* Which faces are a stack depends only on how alike they are, not on what each would be suggested: faces
that would be suggested different names by themselves, or a name and none, can be in one stack. The faces of a stack are suggested
**one name together, or none**: a person's score is the mean of the scores of the stack's faces against that person, and the best
person is suggested when that passes the bar and the margin, as for a single face (`Together` in
`crates/engine/src/faces_arrange.rs`). So one shot in which somebody looks like another person no longer takes that name when the
rest of the shoot says otherwise, and a shot that is too poor for a name by itself gets the one of the others.
The person who is best on the whole need not be among the few best people kept for each face; the bound kept above everyone else's
score tells when others have to be scored, so the suggestion is what scoring every face of the stack against everybody gives.

- *A face that rejected the name* leaves the stack, and the others keep it; what it rejected does not count in their score. It
  stands by itself with the next name that passes for it, or none. Several faces that rejected the name are still near-identical, so they are a
  stack of their own. When nothing is suggested for the stack, everything stays together.
- *The loupe and the name box* show a stacked face the stack's suggestion, as the last run found it. When the library changed since that
  run (you just named a face, say), a face goes by itself until the next run is done, as it does before the first run. It also goes by
  itself when `faces.suggest` is given a bar or a margin to try. The ranking of names in the name box stays the face's own.
- *A folder can differ from the whole library.* Stacks are made of the faces in view (*Scope* below), so a stack's suggestion is that of
  its faces in view. The setting and the magnet faces never depend on the view.
- *Runs before.* Which faces are stacked together can depend on the runs before (a stack stays as it was while its faces are there);
  what given stacks are suggested does not.

The tile reads the name with a question mark ("Agne?") and the count. It sorts among the suggested faces by the stack's score, as a
single face does by its own. The tick names every face of the stack with the suggestion in one undo
step (`faces.nameFaces`), and so does the arrow "all above" for every stack among the tiles it covers (its tooltip counts faces).
The cross, and the Delete key on a selected stack, reject the suggestion for every face of the stack in one undo step
(`faces.reject` with the name, stored on each face exactly as rejecting a single face stores it), and the stack stays in place as a
**?** stack until the view is left: when the run that works out the suggestions again has not finished, the tile is kept as it was
(one tile with all its faces) while every face of it is one whose suggestion was rejected in this visit; a face of it that is named
or loses its box meanwhile just leaves the tile, which stays in place with the faces that are left (shown by the first of them), and
a face the scan adds waits for the run. Afterwards the stack is suggested the next name that passes, or none. When the suggestion
of a stack on the screen changes because of a naming elsewhere, its tile stays where it is.

- *Scope.* Stacks follow the People view's source and filters: only faces in those photos are stacked, and a count shows
  those faces; a stack left with one face in scope is that face alone.
- *The bar.* Two faces are alike enough when the cosine of their embeddings, the measure the suggestions use (not the
  person's score, which is the mean of the two closest faces), reaches the bar. The bar is calibrated from the library's own
  named faces: **the 99.9th percentile of the similarities between faces named as different people, plus 0.05**
  (`BAR_PERCENTILE`, `BAR_MARGIN`), **kept between a floor of 0.75** (`MIN_BAR`) **and a ceiling of 0.85** (`MAX_BAR`). The
  floor is clearly stricter than the suggestion bars of the known models (0.40 and 0.55; 0.45 for others), because naming a
  stack names faces nobody looked at one by one. With fewer than 1,000 pairs of faces of different people (`MIN_PAIRS`: nobody
  or one person named, or only a few faces) a percentile says nothing and the bar is the floor. A percentile, not the highest
  similarity: in a large library one lookalike or mislabelled pair (a face named as two people in two photos) is always
  somewhere, and as the highest it drove the bar to 1 and more, so that four near-identical faces of one shoot stayed four
  tiles. Now such a pair is under 0.1 % of the pairs and moves nothing, and no library puts the bar above 0.85 (faces at 0.86
  stack whatever pair of different people reaches 0.99). Where the cosines are not alike enough the percentile is lower and
  the bar is the floor. **The bar in use** is in the `faces.unnamed` reply as `stackBar` (null until a run has finished) and
  in the tooltip of the subtitle under **Unnamed faces**, so that it can be reported and the constants tuned. The similarities
  are counted in 2,000 bins from -1 to 1 (a bin is 0.001 wide; the percentile is the top of the bin it falls in). The counts
  are kept between runs with the faces they were made of, per person: a naming takes away the pairs that involve a person
  whose named faces changed (as they were) and counts them again (as they are), against everybody, so a change costs what it
  changed; the cost of the first count is in the tables below.
- *No chaining.* A face joins a stack only when it reaches the bar against **every** face already in it, so A like B and B
  like C with A not like C never end up together. (A face that reaches the bar against all faces of a stack also reaches it
  against their average, which is what finds the stacks worth comparing face by face.) A stack holds at most 4,500 faces,
  which bounds what one more face costs to compare. Naming, rejecting and removing boxes take any number of faces in one command.
- *Faces nothing can be said of.* A face without an embedding, one of another length than its neighbours (another model) or one
  with a non-finite number is never stacked.
- *Where it runs.* In the same background run that scores the faces (the **Comparing unnamed faces** row, cancellable,
  checked between chunks of 256 faces), after the scoring; the row's progress is half scoring and half stacking. Until the run
  is done every face is a tile of its own; a caller that waits gets the stacks. What a run found is kept for the next: a stack
  whose faces are all still there stays as it is (whatever they reject or are suggested), a new face joins the stack it fits or is compared with the faces that have no stack, faces already compared with each other are not
  compared again, a stack that lost a face is looked at again, and another bar starts afresh.
- *Every pair is compared,* however large the library is, so no pair of look-alikes goes unseen. Each face in turn is compared with every
  face that has no stack yet, but for the ones before it: they looked at it already. The run takes 256 faces at a time past 64
  others at a time, which stay in the processor's cache meanwhile, because a plain loop over hundreds of thousands of faces waits
  for memory most of the time. Libraries with more than about 2,000 unnamed faces used to compare each face only with the faces in
  the two groups nearest to it, which left near-identical faces in different stacks or in none. What it costs is measured in *What
  the stacks cost*.

**The order is worked out in the background.** The window asks for the list without waiting (`faces.unnamed` with
`wait: false`), so a click never waits for the scoring. The answer is the best order there is now: every face that is still
unnamed keeps the order and the suggestion already worked out for it (a face whose box or rejections changed shows no old
suggestion), faces not scored yet go with the faces that have no suggestion, and a face you just named is gone at once, so its
tile leaves and the tiles after it move up one place. The answer says `ordering: true` until the thread (the **Comparing unnamed
faces** row in the activity stack, which can be cancelled) is done; `faces.pump` takes the result in and
counts it (`ordersDone`), and the window asks again when that count moves, and not on every frame. The window calls `faces.pump`
on every frame that is drawn, but the pump itself looks only every 50 ms while the scan has work or an order is being worked
out and about every second otherwise; asking for an order that is not complete wakes it at once and asks for a frame every
50 ms until the order is in, so a result is taken in within a few frames, with the mouse still. The
new list is merged like any other, so the tiles in view keep their places. When the People view is opened, or the source or a
filter changes, there is no list on screen to keep places in and the list is sorted afresh; while that order is not complete
the section shows **Comparing the faces to suggest names and find look-alikes…** instead of tiles, since tiles shown now would jump when the order came in.
Every other caller (the command line, MCP, the control channel, tests) gets the complete order by default: `faces.unnamed`
without `wait: false` waits for the thread, and gets an error, not a half order, when the run it waits for is cancelled
from the activity stack, ends without a result or cannot be started. `wait` must be `true` or `false`; anything else is refused.

A run that is cancelled, dies or cannot be started is not the final order. The answer then says `complete: false`,
`ordering: false` and `stopped: true`: with no list on screen the section says **Comparing the faces stopped before it finished.** with
a **Compare again** button, and with tiles on screen the subtitle says the order is not final and the same button is
there. Nothing starts the run again by itself for the same faces and names (so a thread that cannot be started is not
tried on every ask, and what the last run kept is not lost by the failure); the button asks with `restart: true`. When the
catalog revision moves while a list is on screen the list is asked for again, and so is it when a result is taken in, except
that while the scan is still finding faces a result taken in does not make the window ask before the ten seconds are up (asking
would start the next run at once, and the scan would keep one going all the time); a status with no tiles under it asks at once.
Quitting does not ask about the order's row in the activity stack: its result is worked out again when it is next asked for.

Click the name under a person's card to rename them in place: the shared name box opens there with the name selected
and offers the people already named (no face to rank them by, so no suggestions). A name nobody has renames every face
of that person at once, as one undo step; a change of capitalization alone counts. The name of another person asks
first: a confirmation that states both names and how many photos each is in, with **Combine** and **Cancel**. Combine makes
one person in one undo step (Undo separates them again); Cancel and Esc leave everything as it was. A click on the
picture still opens the person's page.

The faces are put in order on a thread of their own, so the window never waits for it. After an edit the last finished
order stays on screen, without the faces just named, until the new one comes in; opening People before there is an order
says "Putting the faces in order…" until the first one is ready. A run reuses the last one's comparisons with the
named people and redoes only those that changed: after a naming, the unnamed faces are compared with that person again
and with nobody else. The look-alike order is worked out again in full whenever the set of unnamed faces changes. While the scan runs, the list
takes in what the scan found at most every ten seconds, and at once when the scan is done.

The cards and the unnamed faces are those of the photos the view shows: the source chosen in the sidebar (a folder, an
album, Picks, Recently Added…), whose name follows the **Named People** title, narrowed by the filter bar (a date, a
rating, a keyword…; a person filter aside). Show a shoot's folder to name the faces in it. All Photos, Missing Photos and
Recently Deleted list everyone in the library, and a file only browsed in a folder holds no one until it is added to the
library. A person's page, Rename Person and the suggested names still look at the whole library. With an "in the
last N days" rule (in the filter bar or a smart album shown), the cards and the unnamed faces move on with the clock as
the grid does.

Right-click a person's card, or use **Rename Person…** on their page, to rename every face of that person in the library
at once (`faces.renamePerson`). The name is matched the way the cards are grouped (trimmed, ignoring capitalization) and
every face of the person gets the exact new spelling, so a change of capitalization alone updates them all. The person
keeps their id. The faces in deleted photos follow too, so restoring one does not bring the old name back. The
dialog says in how many photos that is. If the new name is already someone else, it refuses until **Combine with the existing
person** is ticked; that moves the faces to that person, and Undo separates them again. Cancelling changes nothing. A person filter
(one person or several), smart albums and filter presets for this person, the open person page and the way back to it follow, and
so they do when it is undone or done again (*People have an id*). Nothing is written back to the files.

The thumbnail-size slider in the bottom bar sizes the faces here too, with limits of their own. Every face is shown by the
same kind of box: the detector's own box once the scan has looked at it (kept beside its embedding), so a loosely drawn box
from another tool does not make one face look farther away than the next; before the scan has looked at a face it is shown
by its own box.

#### The worst boxes last

The detector also boxes things that are no face, or a face nobody could recognise: the back of a head, a blur, a patch of cloth.
Those boxes come **after everything else** in the Unnamed faces, the clearest first, also when one has a suggestion and also with
**Stacks first** on. A line in the grid, **Boxes without a clear face, the clearest first**, says where they start; they begin on a
row of their own under it. They are worked with like any other face: named, selected, rejected, their boxes removed.

Which boxes these are is decided by one number per face, its **quality**, and a fixed limit, 0.975:

`quality = look + min(length, 15) / 50`

- **`look`** (0 to 1) is a second look by the face detector. The box alone is cut out of the photo at twice its size and
  shown to the detector, turned upright by the eyes, nose and mouth it found in the photo, and it says how sure it is that there is
  a face in the middle. When that is less than 0.8 the cut-out is also shown as it lies in the photo turned by 90, 180 and 270
  degrees, and `look` is the best score of them all: a clear face that lies on its side or is upside down is a clear face.
- **`length`** is the length of what the recognition model gave for the face (as it is and mirrored, added up) before it was scaled
  to length 1. SFace, the model this was studied with, gives longer outputs for clearer faces. That is not known of other
  models, whose lengths are on scales of their own, so with another model every face gets the full 0.3 and the second look alone
  decides (a face is among the last when `look` is under 0.675).

The limit is a fixed quality and not a share of the library, so a library of clear faces has no such boxes; on the two libraries it
was chosen on it was 7 and 9 % of the unnamed boxes. A **stack** goes by its most typical face, the one it is shown by. A face
**without a quality** keeps the place it has without this. Only the Unnamed faces use the quality: suggestions, stacks and a
person's page do not.

A new face gets its quality in the scan that embeds it. Faces embedded before there was a quality get it **in the background**, when
the scan has no photo left to search or embed and no previews are being built, the People view's photos first: their picture is read
once more, the detector takes its second look and the recognition model runs again for the length only. What it gives is not
stored and **no embedding is made or written again**. The activity row **Checking how clear the faces are** shows it. Cancelling it
stops it until the next launch, or until `faces.quality` is called with `restart: true`; it goes on where it was, since what was
measured is kept. It needs the face detector to be installed. Tiles on screen stay where they are when their quality comes in; the
list is sorted afresh when the view is opened again or its source or filter changes.

Both numbers are kept beside the embeddings, in `face-quality-<model id>.bin` in the library folder, one file per model. It can be
deleted: the faces are then measured again. `faces.quality {id?, index?}` reports the quality of a face with its two parts and the
limit, and `faces.unnamed` marks the entries that are among the last with `last: true` and counts their faces in `last`.

**How well it does.** Measured on a sample of each of the two libraries the limit was chosen on, 3,000 unnamed and 1,500 named faces
each, and the boxes removed there by hand because they held no face:

| | Photographs | Generated pictures |
| --- | ---: | ---: |
| Unnamed boxes that go last | 9.2 % | 7.0 % |
| Boxes a second detector finds no face in that go last | 85 % | 79 % |
| Removed boxes without a face that go last | 91 % | 91 % |
| Faces only a look turned by a quarter finds that go last | 1 of 53 | 1 of 16 |
| Named faces that would go last | 0.5 % | 0.6 % |

On three pictures of this repository (four faces, `docs/images`) the quality is 1.23 to 1.24 upright and 1.07 to 1.22 with the picture
turned by a quarter, a half and three quarters; 72 boxes without a face reach at most 0.64. The weak spot is drawn faces in profile,
which the detector often does not recognise any way round.
**What it costs.** Measured in a release build on the CPU, a 32-thread desktop, one call at a time (the middle of 15; `cargo test
--release -p lightcraft-engine --lib face_quality_cost -- --ignored --nocapture`, with `LC_YUNET_MODEL` and `LC_SFACE_MODEL` naming the two model files):

| Step | Time |
| --- | ---: |
| The whole photo through the detector (once a photo, as before) | 58 ms |
| The face through SFace, as it is and mirrored (as before) | 68 ms |
| The second look at a face it is sure of | **+52 ms** |
| The second look at a face it is not sure of (three more looks) | **+203 ms** |

On the two libraries the limit was chosen on the detector ran 1.3 and 1.5 times a face, so a new face costs about 70 to 80 ms more on the CPU. On the
graphics card, where one run takes 21 ms (*On the GPU*), that would be about 30 ms, which is an estimate. The length costs nothing: it
was worked out before too, and dropped. A face scanned before costs that and its two runs of SFace again, and its photo is read
and searched once more. The file takes 32 bytes a face.

#### The cost of the order

Putting the Unnamed faces in confidence order scores every embedded unnamed face in scope against every named person
(the mean of the two closest faces of each person, as the name box ranks them), whether or not the face is listed: the work
is unnamed faces times named faces times 512 numbers, and then a pass over every pair of the (at most 1,500) faces without a
suggestion to put look-alikes together. It is the one part of the People view that grows with unnamed faces times named
faces, so it never runs on the window's thread, and a change pays only for what it changed.

**What runs where.**

- *On the window's thread*, when the window asks (`faces.unnamed` with `wait: false`: once per catalog revision, once per
  result taken in, and at most every ten seconds while the scan learns faces, a result taken in then included): listing the unnamed faces, looking up what was
  already worked out for each, sorting, and building the answer. That is linear in the faces listed, never faces times named
  faces. The run needs the faces of the whole library (for the setting), also when the view shows one folder: they are kept photo
  by photo with their fingerprints (each one's box, rejections and the start of its embedding), so an ask passes over the photos and
  looks only at those that changed (`crates/engine/src/faces_library.rs`). Nothing is scored there.
- *On a thread of its own* (the **Comparing unnamed faces** row in the activity stack: one run at a time, checking its
  cancel flag between chunks of 256 faces, leaving one of rayon's threads to the window): the scoring and the look-alike
  chain. `faces.pump` takes its result in. A run whose inputs changed while it ran is finished (what it kept is where the next
  run starts), shown only as the best order there is and never as the complete one for the new inputs, and followed by a run
  for them. A run is cancelled when another library is opened and when its row's cancel is pressed.
- *On the caller's own wait*, for every caller that does not say `wait: false` (the command line, MCP, the control channel,
  tests): the same run on all of rayon's threads, with the caller waiting for it, so it gets the complete order.

**A change rescores only what it changed.** For each unnamed face the run keeps its four best people with their scores and a
bound above everyone else's (about 150 bytes a face; a score for every person would be some 140 MB at 60,000 faces and 600
people). A rename changes none of this, and no run starts for it. Naming, un-naming, merging two people, rejecting a name and moving or
removing a box change the named faces of some people, or one face's own box or rejections. Faces are then scored again only
against the people whose named faces changed (one person for a naming), and a face whose own box, embedding or rejections
changed is scored against everybody. When a change leaves a face with fewer than two best people known for certain (a person
fell out of its best four) that face is scored against everybody too. The result is exactly what scoring everything again
gives, the same suggestion, score and order for every face: the tests compare after every step of random sequences of those
changes, with many seeds. Another model is scored again from scratch; another bar for suggestions only changes which of the
kept scores pass it (that rescores nothing, and the result is the same as scoring everything again). A face's entry is cut to
16 people when more than that tie exactly (identical embeddings, one photo under many names), and that face is scored against
everybody again on the next run, so what is kept stays bounded. A named face is told apart by its photo and box, not its region
number, so removing a box scores nobody again; faces of one photo with the very same box are told apart by their order.

Measured in a release build with synthetic embeddings, on the final code (`cargo test --release -p lightcraft-engine --lib
face_unnamed_cost -- --ignored --nocapture`; `RAYON_NUM_THREADS` sets the thread count; one run each on a 32-thread machine
with other work going on, so figures vary with load and the last digit means little). Each of the first three columns is the
time until the order was complete, in the background (what the window does not wait for); "Before" is the same work as it was
before the order moved to its own thread, when all of it was on the window's thread (measured on that earlier code, not rerun
here). The last two columns are what the calling thread waits for: `faces.unnamed` without waiting, which lists, looks up what was
worked out and sorts, and **More** on a person's page (`faces.person`, out of scope of this change and still on the calling
thread; a person of 11 faces, listed so the cost can be compared).

8 threads:

| Unnamed faces | Named faces (people) | First arrangement (before) | After one naming (before) | Scan finds 2 % more (before) | `faces.unnamed` on the calling thread (first / unchanged / after a naming) | More |
|---|---|---|---|---|---|---|
| 10,000 | 3,000 (300) | 0.32 s (0.40 s) | 41 ms (0.32 s) | 88 ms (0.39 s) | 19 / 17 / 19 ms | 4 ms |
| 30,000 | 3,000 (300) | 0.81 s (1.05 s) | 74 ms (1.3 s) | 0.14 s (1.65 s) | 31 / 34 / 35 ms | 14 ms |
| 60,000 | 3,000 (300) | 1.6 s (3.0 s) | 0.12 s (2.9 s) | 0.14 s (3.05 s) | 56 / 56 / 62 ms | 26 ms |
| 30,000 | 6,000 (600) | 1.7 s (5.85 s) | 74 ms (5.95 s) | 0.15 s (6.2 s) | 32 / 32 / 37 ms | 13 ms |

4 threads:

| Unnamed faces | Named faces (people) | First arrangement (before) | After one naming (before) | Scan finds 2 % more (before) | `faces.unnamed` on the calling thread (first / unchanged / after a naming) | More |
|---|---|---|---|---|---|---|
| 10,000 | 3,000 (300) | 0.63 s (0.59 s) | 38 ms (0.53 s) | 0.11 s (0.58 s) | 16 / 19 / 17 ms | 4 ms |
| 30,000 | 3,000 (300) | 1.8 s (2.6 s) | 75 ms (3.0 s) | 0.16 s (3.4 s) | 29 / 34 / 35 ms | 15 ms |
| 60,000 | 3,000 (300) | 3.4 s (5.6 s) | 0.12 s (5.55 s) | 0.21 s (5.4 s) | 48 / 56 / 58 ms | 28 ms |
| 30,000 | 6,000 (600) | 3.8 s (14 s) | 73 ms (12.9 s) | 0.22 s (13 s) | 30 / 33 / 35 ms | 15 ms |

Reading the tables:

- The first arrangement is no slower than it was (with 4 threads, where the background run leaves one thread to the window,
  the smallest case is a little slower). It happens once for a view, in the background, with the Unnamed section showing a
  status meanwhile. After that a naming, which was the same seconds again with every click, is 40 to 125 ms until the order
  is complete; scoring one person against every face is a few milliseconds of that, the rest being the two listings of the
  faces. The scan finding faces costs the new faces' scores and the look-alike pass again: 0.09 to 0.22 s, in the background.
- What the calling thread waits for does not grow with the named faces, only with the unnamed faces: the listing, the sort and the
  answer for the 3,000 faces listed. When this was measured, with the fingerprints worked out on every ask, it was 16 to 62 ms for 10,000
  to 60,000 unnamed faces (under four frames) whether it is the first ask, asked again unchanged or asked after a naming (the
  same list work each time, which is why the three figures match). A view of several hundred thousand unnamed faces is where it
  would be felt. The fingerprints have been kept between calls since.
- **More** on a person's page is out of scope here: it is the person's unnamed look-alikes against every face of theirs,
  on a thread of its own (see "What More costs").
- A first arrangement of 30,000 faces against 6,000 named takes 1.7 s with 8 threads and 3.8 s with 4: the longest the Unnamed
  section shows its status in a library of that size. Narrowing the source or the filters does not shorten it: the library's faces
  are all scored for the setting (see "What working out the setting costs").

**What comparing by person changed.** The same harnesses on the code just before and just after faces were compared by the
person's id instead of the name (release builds, 8 threads, run in turn on the same machine, before / after, two runs of each):

| Unnamed faces | Named faces (people) | Harness | First arrangement | After one naming | Scan finds 2 % more | After a rename |
|---|---|---|---|---|---|---|
| 60,000 | 3,000 (300) | `face_unnamed_cost` | 9.98, 10.00 s / 10.02, 10.05 s | 105, 104 ms / 92, 95 ms | 0.56, 0.54 s / 0.54, 0.56 s | 103, 107 ms / 62, 62 ms |
| 30,000 | 6,000 (600) | `face_unnamed_cost` | 4.04, 4.06 s / 4.21, 4.19 s | 64, 71 ms / 60, 57 ms | 0.28, 0.29 s / 0.27, 0.28 s | 62, 62 ms / 39, 40 ms |
| 60,000 | 3,000 (300) | `face_unnamed_stacks_cost` | 5.22, 5.09 s / 5.16, 5.21 s | 192, 193 ms / 171, 180 ms | 0.41, 0.40 s / 0.37, 0.39 s | 143, 147 ms / 94, 97 ms |
| 30,000 | 6,000 (600) | `face_unnamed_stacks_cost` | 3.04, 3.02 s / 3.00, 3.02 s | 91, 91 ms / 82, 88 ms | 0.24, 0.24 s / 0.24, 0.24 s | 77, 80 ms / 60, 53 ms |

The first arrangement took the same time to within 4 % either way, with the same number of comparisons, and a change takes no
longer. What is left after a rename is listing the faces twice: no run starts and nothing is scored
(`a_rename_and_its_undo_score_nothing_and_every_answer_has_the_new_name_at_once`).

**What working out the setting costs.** Measured on made-up faces in a large library's numbers (16,000 named faces of 180 people and
227,000 unnamed ones, 512 numbers each; release build, 32 threads; `face_setting_cost` in
`crates/engine/src/tests/face_unnamed_cost.rs`):

| Step | First run | After one naming | Nothing changed |
|---|---|---|---|
| Listing the library's faces (calling thread) | 124 ms | 8 ms | none |
| Every unnamed face against the named ones (which the suggestions need too) | 26 s | 0.15 s | 0.09 s |
| Every named face hidden in turn, against the others | 2.0 s | 15 ms | 9 ms |
| Counting every bar and margin, the known share and the choice | 3 ms | 3 ms | 3 ms |
| The search for magnet faces (10 found among 25,000 suggestions) | 23 ms | 19 ms | 20 ms |

With the same numbers but a few people who have most of the named faces, as real libraries have, the search for magnet faces takes 70
to 76 ms. It is made in full in every run: only which faces are magnets is kept between runs, and nothing for each unnamed face. While it
runs it holds about 100 bytes for each unnamed face that has somebody with a magnet among its two best people.

The first run is once a session, in the background. Because the setting comes from the whole library, that run scores every unnamed
face of the library, also when the view shows one folder; only the stacks and the look-alike order are of the view alone.

**What More costs.** Opening a person's page scores every unnamed face against every face of theirs
(`crates/engine/src/person_suggestions.rs`). The comparing is done on a thread of its own (`crates/engine/src/more_worker.rs`),
on every core but one, from the page's first ask until the pass is complete, whether the page is still on the screen or not;
a pass that takes longer than a moment has a row in the activity stack, **Comparing unnamed faces with a person's faces**, with the person's
name. The page shows the best matches found so far with the count of faces checked; an ask that gives the thread new work (a
confirmation, an undo) waits for it up to the page's few milliseconds, so a small pass is in that answer. Each unnamed face
keeps its closest few faces of theirs, so a face they gain costs one comparison for each unnamed face, and one they lose only
the comparisons for the faces whose closest ones it was.
More looks only in the People view's photos, but what was compared for the faces of other photos is not lost: those faces
are kept aside with it (and kept up to date with the faces the person gains and loses), so another view, overlapping or not,
compares only its faces that were never compared, and the whole library, once compared, needs nothing more in any view.
What was worked out for a person is kept in the library folder, one file per person, by id (`face-more-<model id>/<id>.bin`), written when a
pass is complete (at most every 30 seconds), when another person's page is opened and when LightCraft closes; the 32 people
written or opened most recently are kept. Opening their page in a later session reads it and compares only what changed
meanwhile: faces named, unnamed, found or embedded again (a face is the same only at the same photo, region and embedding). A
file holds each unnamed face's two closest faces of theirs, about 45 bytes a face (some 10 MB for 220,000 unnamed faces); a
damaged file, or one of another model, is ignored and the pass is done again. Faces that a scan finds while a pass is running wait for the next one.
While a pass runs, the faces listed before it began that it has not scored again yet are answered in `rescoring`, with the
score they had, so the page keeps their tiles: a face in neither list has gone (named, rejected or its box removed), and only
then does the face after it move into its place. Without them every confirmation would look, part-way through, as if most
faces had gone, and the page would put them all in a new order (`crates/ui-egui/src/tests/person_more_order.rs`).
The scores are those of scoring from scratch; the tests compare after random changes. `faces.person` without `budgetMs` waits
for all of it. The times have not been measured since this replaced the earlier score cache
(`cargo test --release -p lightcraft-engine --lib face_person_cost_of_more -- --ignored --nocapture`).

**What the stacks cost.** The stacking is part of the run above, after the scoring, and only on that thread; the window's
thread does nothing more than list the stacks the last run found (the calling-thread columns are what they are without stacks, give or take 10 ms: see below).
- *The first arrangement* compares every pair of the faces that may share a stack. Measured with `every_pair_cost` (release build,
  an i9-14900K, one run each, made-up faces of people with one to hundreds of shoots, all in one pool, the bar at 0.75; the
  stacking alone, without the scoring; memory is the peak of the whole test process, the faces themselves included):

  | Faces | Numbers a face | Threads | Tiles | Every face | 1,000 faces more | Memory |
  |---|---|---|---|---|---|---|
  | 60,000 | 128 | 16 | 34,945 | 0.8 s | 0.06 s | 66 MB |
  | 240,000 | 128 | 16 | 138,893 | 11.2 s | 0.24 s | 226 MB |
  | 240,000 | 128 | 8 | 138,893 | 15.7 s | 0.32 s | 225 MB |
  | 240,000 | 128 | 4 | 138,893 | 25.7 s | 0.34 s | 225 MB |
  | 240,000, of them 30,000 near-identical ones of one person | 128 | 16 | 121,297 | 8.7 s | 0.22 s | 219 MB |
  | 240,000, of them 30,000 of one person about as alike as the bar | 128 | 16 | 122,173 | 9.5 s | 0.22 s | 222 MB |
  | 240,000 | 512 | 16 | 139,350 | 35.8 s | 0.50 s | 616 MB |

  A cancelled run ended within 15 ms at every moment tried. The time grows with the square of the tiles. The shortcut this replaced
  took 26 s for 240,000 faces of 128 numbers and 3.2 s for 60,000 (16 threads, made-up faces with somewhat fewer single ones, where
  comparing every pair took 9.6 s and 0.8 s) and left 6,743 and 750 tiles more than there had to be.
- *A change* costs what it changed: a naming that changes no bar compares nothing again (the stacks and the faces already
  compared are kept), the scan finding 600 faces (300 without a suggestion) compares them with the faces that have no stack,
  0.2 to 0.3 s in the background at 30,000 unnamed faces. A change of the bar starts the stacking afresh (the cost of the first
  arrangement). A rejected name compares nothing again. The bar is the top of a 0.001 bin of a percentile, so it moves only when a naming changes the similarities
  of different people enough to move the 99.9th percentile into another bin (and a library of fewer than 1,000 such pairs, or
  with a percentile under 0.70, stays at the floor, 0.75, whatever is named).
- *The calibration of the bar* counts the similarities of the named faces of every person to those of every other once, into a
  histogram of 2,000 bins: 18 million comparisons of 512 numbers for 6,000 named faces of 600 people. A naming takes away the
  pairs of the people whose faces changed (as they were) and counts them again (as they are), against everybody, and
  changes nothing else, so it costs what it changed. Measured with `face_calibration_cost` (release builds, random
  512-number faces of people of ten faces each, one run each, `RAYON_NUM_THREADS` 8 and 4; the time of one
  `Calibration::bar`, which is the whole of the calibration's part of a run):

  | Named faces (people) | First (8 threads / 4 threads) | After one naming | After a merge of two people | Unchanged |
  |---|---|---|---|---|
  | 3,000 (300) | 22 ms / 42 ms | 2.7 / 2.9 ms | 3.6 / 3.9 ms | 0.25 ms |
  | 6,000 (600) | 81 ms / 159 ms | 5.4 / 6.2 ms | 7.6 ms | 0.55 ms |
  | 12,000 (1,200) | 340 ms / 669 ms | 12.6 / 12.4 ms | 17 / 15 ms | 1.3 ms |

  So the calibration is 3.5 % of the first arrangement at 30,000 unnamed faces against 6,000 named (81 ms of 2.3 s with 8
  threads, 159 ms of 4.7 s with 4) and a few milliseconds after a change, inside the figures above: the harness numbers
  of that time (`face_unnamed_stacks_cost`, 8 threads: 30,000 against 6,000 first arrangement 2.29 s, after one naming
  98 ms, scan finds 2 % more 0.28 s; 4 threads: 4.70 s, 100 ms, 0.32 s) were the ones without it to within the noise
  of a loaded machine. What is kept is one `Arc` per named face and 2,000 counters, and the work is checked against the
  cancel flag once per person.

- *All unnamed faces are one pool,* whatever each would be suggested. Measured with `face_together_cost` (the same command with that name,
  release build, one run each): 16,000 named faces of 180 people and 227,000 unnamed ones, in shoots of eight near-identical faces,
  embeddings of 512 numbers. "Apart" is the stacking as it was, the faces suggested each person and those without a suggestion each among
  themselves. Every stack is given its name in the last column:

  | Threads | Run | Scoring | Stacked apart | One pool | A name for each stack |
  |---|---|---|---|---|---|
  | 8 | first | 86 s | 68 s | 105 s | 16 ms |
  | 8 | after one naming | 5.4 s | 0.23 s | 0.17 s | 14 ms |
  | 8 | unchanged | 0.07 s | 0.11 s | 0.12 s | 13 ms |
  | 4 | first | 156 s | 121 s | 187 s | 21 ms |
  | 4 | after one naming | 8.9 s | 0.28 s | 0.18 s | 20 ms |

  So the first run takes about a quarter longer in all (3 min 16 s against 2 min 40 s with 8 threads, the hidden named faces included), once
  per session and in the background; with embeddings of 128 numbers, as SFace makes, the stacking takes less than half of that (the table
  above). A later run costs no more than before: a face that is suggested somebody else is not compared again. The peak of the whole
  test process was 1.08 GB, half of it the embeddings themselves, with both ways of stacking kept in it.
- *A name for each stack* reads the scores that are kept, and scores others only when the bounds leave it open. With people who look so
  much alike that the bar came out at 0.545 with a margin of 0.095, it took 17 ms too. At worst it scores every stacked face
  against everybody again, which is what the first scoring costs.

The time until the order is complete with stacks of all kinds, a quarter of the unnamed faces being of people nobody has named (groups
of 50 around one face, which stack) and half of them as alike to a named person as that person's own faces are (so they stack under that
name): `face_unnamed_stacks_cost`, the same command with that name, one run each:

| Unnamed faces | Named faces (people) | Threads | Stacks in the list (with a name, their faces) | First arrangement | After one naming | Scan finds 2 % more | `faces.unnamed` on the calling thread (first / unchanged / after a naming) |
|---|---|---|---|---|---|---|---|
| 10,000 | 3,000 (300) | 8 | 249 (150, 5,000) | 0.61 s | 36 ms | 0.10 s | 17 / 14 / 17 ms |
| 30,000 | 6,000 (600) | 8 | 603 (300, 15,000) | 3.0 s | 88 ms | 0.25 s | 37 / 29 / 32 ms |
| 60,000 | 3,000 (300) | 8 | 1,059 (150, 30,000) | 5.3 s | 0.19 s | 0.40 s | 74 / 48 / 61 ms |
| 10,000 | 3,000 (300) | 4 | 249 (150, 5,000) | 1.2 s | 40 ms | 0.12 s | 16 / 15 / 17 ms |
| 30,000 | 6,000 (600) | 4 | 603 (300, 15,000) | 6.6 s | 0.10 s | 0.33 s | 34 / 29 / 34 ms |
| 60,000 | 3,000 (300) | 4 | 1,059 (150, 30,000) | 11.0 s | 0.23 s | 0.55 s | 74 / 45 / 57 ms |

Stacked apart by suggestion, the first arrangement took 0.50, 2.7 and 4.3 s with 8 threads and 0.87, 6.8 and 9.5 s with 4, and the
scan's 2 % more 0.10, 0.23 and 0.33 s and 0.12, 0.30 and 0.51 s. A naming looks again at the stacks that lost a face (32 to 199 faces
here).

Listing the faces of a stack as objects with two boxes each had made the calling thread take 90 to 181 ms: a stack lists each face as one
short array, `[photo, index, box, view box]`, with the same box to show it by as a single face has. The test
`a_stack_lists_its_faces_compactly_...` fails if the objects come back.

The stacks listed are the entries among the first 3,000 of the list (the faces with a suggestion come first, so with that many
suggestions the stacks without one are further down than the list is cut); `stacks` in the answer counts all of them.

#### What the suggested people cost

Gathering is every face of the library against every other one, for the joining bar, and then the faces of the view against each other.
With embeddings of 512 numbers, 16,000 named faces of 180 people and 227,000 unnamed ones in shoots of near-identical faces, in a release
build with 8 threads (`cargo test --release -p lightcraft-engine --lib face_gather_cost -- --ignored --nocapture` with
`RAYON_NUM_THREADS=8`, one run each on a machine with other work going on):

| Faces of the view without a suggestion (stacks and single faces) | First | Unchanged | After one naming | Scan finds 2 % more |
|---|---|---|---|---|
| 5,000 (641) | 247 s | 0.28 s | 0.29 s | 5.4 s |
| 30,000 (3,848), people who look much alike | 247 s | 0.29 s | 0.29 s | 6.0 s |

- All of it is on the thread of its own, after the order is complete. What the calling thread does to hand the faces over took less than
  half a millisecond.
- The first run makes 28,000 million comparisons, once per session: the library is stacked first and then gathered at 21 bars at once.
  The size of the view hardly matters beside that.
- Finding the named faces that lie among somebody else's (Suspected Face Mistakes) is part of these times: 14 to 18 ms of every run,
  and no comparison of its own.
- The groups at every bar are kept for the session. A naming changes who is counted, not how alike two faces are, so it costs no
  comparison. New faces are compared with all others. When more than a fifth has come or half has gone since the beginning, it begins again, since a
  group depends on the order its faces came in.
### A person's page

In **People**, a click on a person opens their page: **only cropped faces**, never whole photos. The header counts the photos
they are named in, as their card does (a photo with two faces of theirs counts once, and both faces are shown). First the faces named
with their name, then **More**: the unnamed faces that look like them, most alike first, up to 1000. Both use the same tile as the
Unnamed faces: a picture with a name strip under it that is always shown (their name on a confirmed face, their name and a
question mark on a More face). A click on the strip opens the name box: on a More face, type another person's name and press
Enter to give the face to them (it leaves this person's More), or press Enter on the untouched box to confirm it as this
person; on a confirmed face it corrects that one face's name, and emptying the box removes the name. A click on a picture
selects it (Shift-click a range; a double click opens the photo, Escape comes back to the page; Escape with faces selected
clears the selection first), and the box on a selected tile names the whole selection in one undo step. A selection belongs
to one gallery at a time: the Unnamed faces, this person's faces or their More; selecting in another replaces it.
On a More face the hover buttons are the check, which confirms it (one undo step, it moves up into their faces), and `×`, which
says this face is not them (see Rejecting a name below). The `↑` control at the top right of a suggested face confirms that face and every currently shown suggestion
with an equal or higher similarity score. Its tooltip names the person and shows the number of faces before you act.
Hover a suggestion or focus it with the keyboard and press `A` for the same action. The batch is one undo step;
suggestions below that score, previously confirmed faces and faces you rejected stay as they were. Nothing is named
without this explicit action.
**Show photos** puts their photos in the grid; **‹ People** or Escape goes back. A double click on one of their confirmed faces
opens its photo among their photos: the person filter is set to them, so the filmstrip, the arrow keys and the grid hold only
those. (A More face is not named as them yet, so its photo opens without the filter, which would hide it.) While photos opened from
the People view are shown, in any view, a strip above them has a button back, **‹ Back to Ann** (**‹ Back to People** from the Unnamed
faces; `view.returnToPeople`). It, and Escape from a photo, lead to the same place: the page as it was left, scrolled and opened up
as it was, with the person filter there was before. The People button shows everyone, and puts that filter back too. Choosing
another source, or taking the person filter off, ends the way back.
**More follows the same rule.** Every confirmation changes what the person looks like to the engine, and so the score of every More
face; the face after the one confirmed moves into its place at once and the rest of that row stays, and once the engine has
matched again, every other row is sorted by the new scores, by the rule of the Unnamed faces (*The row you clicked in stays*),
undo included; **↑** sorts the whole list again. Opening the page afresh shows the most alike first. **↑** and the A key confirm the faces shown before the tile and the tile itself, not a face
further down that has become more alike since. "More" only holds faces the scan has
already embedded, so it fills in as the scan goes; it shows faces scoring above four fifths of the model's suggestion bar,
since you look at each one before anything is named.

The page follows the People view's photos too (`faces.person` with `scope: "view"`): the faces named as this person and the
count are those in those photos, and More looks for them in those photos. More ignores a person filter that names this same
person (compared trimmed and ignoring capitalization), so filtering to Sasha and opening her page still shows faces that
might be her; every other filter, and a person filter for anyone else, still applies (filtering to Bob on Ann's page finds
Ann among Bob's photos). Of several people any of whom will do, all are left out if the person is one of them; of several
who must all be there, the others still are. More's scores compare against all of the person's named faces in the library, not only the ones in
those photos. A person with named faces in the library but none in these photos keeps their page open: the confirmed
section says "{name} has no named faces in these photos." and More goes on searching these photos for them. The page stays
open when the source or a filter changes. A person nobody has named has no page: "No faces by that name".

#### Confirmed faces in three rows

A person with thousands of confirmed faces would fill the screen with them and push More far down, so the Confirmed section
shows at most **three rows** of tiles (how many fit in a row depends on the window's width). A button under the rows, **Show all**
(without a number: the header counts photos, and a count of faces beside it would only confuse), opens the rest in place and then reads **Show fewer**; with every face in three
rows there is no button. Opening the page again starts with three rows. Beside it, **Select all** selects the faces on screen.

- *Order.* The faces you confirmed during this visit (from More, or by naming) come first, the latest first, inside the three
  rows (they take places there and never add a row, so the page does not jump). Then a **varied set**: the most typical face first
  (the closest to the average of the person's embedded faces), and each next face the one least like the faces already picked,
  so the three rows show the person's different looks rather than five hundred near-identical frames. Faces without an
  embedding yet come after the embedded ones. Opened, the same faces stay at the top and the rest follow in the order the
  Confirmed section had before.
- *Only what is on screen.* Select all, a click-range, the Delete key and the reject buttons act on the tiles on screen, never on
  faces left out of the rows: closing the section drops the hidden faces from a selection.
- *Where it is worked out.* In the engine, by `faces.person` with `varied: N` (the page asks for as many as three rows of a 4,096-point
  window with the smallest tiles hold, 174, so a window change never asks again; a narrower window shows a prefix of the same
  picks). It runs when the page asks for the person again, which is when the catalog changes (and at most once a second while the
  scan learns faces), never per frame; it is a greedy farthest-point pass, N times the confirmed faces times 512 numbers, on rayon's
  threads. Faces whose embedding is missing, has the wrong length or is not a finite number are never picked and follow in
  their own order. `confirmed` stays capped at 5,000 faces; the picks are made among them.
- *Which faces are new.* The window notes which confirmed faces the page had when it was opened and puts any that come later
  first; a source or filter change, or Undo or Redo, starts that over (the faces then in scope are not "new").

Measured in a release build with 5,000 confirmed faces of 512 numbers (twelve looks with noise) and 2,000 unnamed faces for More to
look through, the best of five asks, `cargo test --release -p lightcraft-engine --lib face_person_cost -- --ignored --nocapture`
(`RAYON_NUM_THREADS` sets the threads; one run each on a 32-thread machine with other work going on, so the last digit means little).
"Without" is `faces.person` as it was (most of it is More); "more" is what `varied` adds on the calling thread:

| Threads | Without `varied` | `varied: 21` | `varied: 63` | `varied: 174` (what the page asks) |
|---|---|---|---|---|
| 32 | 55 ms | +9.7 ms | +14.8 ms | **+31 ms** |
| 8 | 86 ms | +9.1 ms | +13.7 ms | **+21 ms** |
| 4 | 148 ms | +7.4 ms | +11.6 ms | **+18 ms** |

So the picks cost 18 to 31 ms, once per change to the person's faces, on top of the 55 to 148 ms `faces.person` already took with
2,000 candidate faces for More (which a person with thousands of faces has always paid; the picks are not the larger part of it).

### Rejecting a name

`×` on a face tile says "this is not that person", and LightCraft remembers it. It is on every tile of the Unnamed faces and of a person's page: on a More face or an unnamed face with a suggestion it rejects the suggested name; on a confirmed face it removes the name and rejects it (the face is then no longer that person's); on a tile with nothing left to reject it removes the face box (see below). The rejected name is kept on the face
itself, in the library only (it is never written into a sidecar or a photo file, and a catalog written before this
existed simply has none). The tile stays where it is with its strip turned to a question mark until you leave the page,
and nothing new is suggested straight away. The face never comes back to that person's More; its next visit to the
Unnamed faces shows its next-best suggestion when one is good enough, and a rejected name is never suggested for it
again. In the name box the names a face rejected are offered last, and typing one anyway names the face and drops the
rejection. What is kept is the person, by id, so a rejection holds under a new name; merging two people moves the rejections to the one who stays in the same undo step. No face is left rejecting the person it is named as: a face that gets a name it rejected, by naming, a merge or a file read again, drops the rejection in the same step, and `faces.reject` leaves a face already called the rejected name alone (it reports it as `skipped`) unless `clearName` is true, as the × on a confirmed face sets it. Edit, Undo takes
a rejection back in one step, however many faces it covered. Re-reading a photo's metadata from its sidecar replaces its
regions with the file's but keeps the rejections of every box that is still there (the same box, to within its overlap), and
synchronizing a folder does the same.

In the loupe the circle with a slash on a suggested label does the same for that one face, in one undo step; the label then shows no suggestion until the photo is shown again, when a next-best one may appear, and the rejected name is never suggested for the face again, in the loupe or in the People view.

### Removing a face box in two steps

Reject works the same on every face tile, in two steps. The first click on a tile that shows a name (a suggestion, or a
confirmed face's own name) rejects it and leaves the tile where it is, its strip turned to a question mark, until you leave
the view; a second click, or the first on a face with no suggestion, removes the face box from the photo. A false detection
is therefore gone in two clicks without leaving the gallery. The removal is catalog only (the sidecar is never rewritten),
and the background scan does not detect the box again: a photo that lost its last face box is remembered as searched.

On a closed stack the cross acts for every face of it: with a suggestion it rejects the name for all of them and removes nothing;
without one it removes the face boxes of all of them, in one undo step, and a message says how many. The Delete key on a closed
stack without a suggestion removes nothing and says why. Open the stack and every face of it is a single tile: its cross rejects the
suggestion shown, or removes the face's box when none is shown, for that face alone, and Delete on the selected open stack removes
all its boxes in one undo step. There is no taking a face out of a stack: the cross says this picture is not this person, and a
face that rejected a name is never in a stack suggesting it.

On a selected tile, reject (and the Delete key, when no name box or other text field has the keyboard) acts on the whole
selection; on an unselected tile, on that face alone. Over a selection it has two levels: while any selected face shows a
name it only rejects those names and removes nothing, and once none does it removes the face boxes of all of them. However
many faces and photos that covers (several boxes of one photo included), it is one undo step, and Edit, Undo brings every
box back with its name and rejections. Face boxes are numbered by their place in the photo's list, so removing one moves
the later boxes of that photo up; the command removes all of a photo's boxes in one edit, and the People view moves its
selection and the tiles it keeps as question marks along with them. Undo and Redo of a removal bring the boxes back at their old places, so after either the view lets go of the selection, the tiles kept as question marks and an open name box rather than point them at another face.


How well it works: on 755 named faces of marble busts from one museum folder (each face hidden in turn and matched against
shots taken more than five seconds apart), SFace named the right person first 95.5% of the time and AuraFace 94.7%; at
the starting thresholds LightCraft suggests (SFace 0.55, AuraFace 0.40) about 97% of the suggestions were right. Busts are
a hard case in some ways (no skin or hair to go by) and an easy one in others (the same sculpture looks the same in every
shot), so check a model on your own photos before trusting it:

`faces.evaluate` tests a model on *your* photos: it hides each named face in turn, asks who it looks like from the others
(ignoring shots taken within a few seconds of it, which would make it too easy) and reports, for each threshold, how many
suggestions it would make and how many were right.

## Face pictures in the People view

Each face on a person card, in Unnamed faces and on a person's page is the face box itself made square, cut out of the
photo with the photo's own look (`Session::face_job`), so that you can tell a face from something the detector took for
one. The box gets a sliver of room on each side (4 % of its longer side, `MARGIN`) and is widened across its shorter side
to a square, centred on the face as far as the frame allows (`face_tiles::tile_rect`). **It never reaches into another face
box of the photo** (unless the two boxes overlap each other): where a face is too close to the next one for a square, the
picture stays narrower and is shown with the background at its sides, so a tile always shows one face. Where the pixels
come from:

- **An unedited raw** (it still looks the way it was imported, the case in which its grid thumbnail is the camera's
  embedded JPEG too) is cut from its **largest embedded preview** (`crates/engine/src/face_tiles.rs`). The preview is
  read the planned way ([raw-preview-reads](raw-preview-reads.md)): the file's header and the JPEG, never the sensor
  data, and the raw is not developed. The preview is used when it holds the square at **at least ¾ of the pixels the
  tile asks for** (up to the 2,560 px the develop path would use); the square is then enlarged by at most 4⁄3, which
  is not visible at tile size (the camera's JPEG is sharpened, so its pixels carry more detail than a binned raw's),
  and is the bound the raw path already accepts when it bins an X-Trans sensor for a preview. A smaller preview, one of
  another shape than the photo (letterboxed, another aspect ratio), one that does not decode, or a file that is offline
  leaves the face to the develop path below.
- **Everything else** (an edited raw, whose edits the camera's JPEG can't take the way the raw does; JPEG, HEIC and
  other files; a raw whose preview is too small) is a develop render of the photo with its crop replaced by the square,
  from the smallest source level that keeps the face sharp, as before.

Measured on two Sony raws on an external 5400 rpm disk (file cache dropped before each face, a centred face box of 4 %
and 10 % of the frame, 176 and 352 px tiles): an α1 ARW (74 MB, 8640 × 5760 Adobe RGB preview) read 70.6 MiB in
0.77–0.92 s per face before and reads 7.8 MiB in 0.20–0.26 s; an A7S III ARW (25 MB, full-size 4240 × 2832 preview)
read 24.3 MiB in 0.38–0.56 s and reads 1.1 MiB in 0.04–0.09 s. The tiles differ from the develop path's by 2–6 levels
of 255 on average (the camera's rendering against LightCraft's camera look, which is fitted to it).

Rendered faces are kept like other thumbnails: in memory, and in the library's thumbnail cache on disk (`thumbs/`,
within the Settings ▸ Performance cache budget, least recently used files go first). The key is the photo's content
hash, its develop settings with the face's square as the crop, the tile size, the renderer version and the camera
profiles, so an edit, another square or a new renderer makes a new picture, and the next launch shows the faces
without reading the originals. Tile sizes are rounded up to a multiple of 16 px, so moving the thumbnail slider
reuses the pictures of its step instead of rendering every face again.

## Commands

Where a command below takes a person's `name`, it takes their `personId` instead if given (`faces.renamePerson`: `fromId` and
`toId`; see *People have an id*). So do the app's own `view.person {name}` (open a person's page; a name nobody has opens an
empty page, which is theirs once somebody gets the name) and `view.returnToPeople`, whose answer has the `personId` of the page
it went back to.

All of this is reachable from the control channel, the CLI and MCP: `faces.models.list`, `faces.models.inspect {path}`,
`faces.models.install {path, acknowledged: true, activate?}`, `faces.models.download {id, acknowledged: true}` (then `faces.models.downloads`, which also installs what has arrived, and `faces.models.downloadCancel {id}`), `faces.models.remove {id}`, `faces.models.select {id}`,
`faces.enable {enabled?}`, `faces.detect {ids?, apply?}`, `faces.index {budgetMs?, ids?}`, `faces.pump` (what the app calls every frame), `faces.suggest {ids?, threshold?, margin?}` (who the unnamed faces of some photos may be; a face in a stack has the stack's suggestion and says `stacked: true`, unless a bar or margin is given), `faces.suggestionSetting {wait?}` (the bar and margin suggestions are shown at, the known share and what is expected of them, and whether they were worked out from the library or are the model's own; has a run made when it is needed and waits for it, unless `wait` is `false`), `faces.magnets {wait?}` (the named faces left out of suggesting because they attract strangers, each with its person and why; has a run made when it is needed, unless `wait` is `false`), `faces.suspects {wait?}` (the named faces that are probably wrong, each with its reasons, and whether that is the whole answer; `wait` as for `faces.magnets`), `faces.rank {id?, index}` (every named person ranked by likeness to one face, read-only, never embeds), `faces.people {scope?}` (the Named People cards and `hidden`, the faces they leave out; `scope: "view"` limits them to the People view's photos, as for `faces.evaluate`'s `scope: "view"`; `view.people` reports how many cards it shows), `faces.person {name, more?, scope?, varied?, budgetMs?, moreOnly?}` (a person's faces and the unnamed faces that look like them; with a matching budget of 1–20 ms in `budgetMs`, suggestions arrive as faces are compared: poll until `complete`, `matching` counts the progress, and `moreOnly` leaves out the confirmed list the caller already holds; `scope: "view"` limits them to the People view's photos; `varied: N` puts the N most varied confirmed faces first), `faces.unnamed {limit?, scope?, wait?}` (every unnamed face, or with `scope: "view"` only those in the People view's photos, first the most confident suggestions, then the stacks without a suggestion, the biggest first (one entry each: `stack: {count, faces: [[photo, index, x0, y0, x1, y1, viewX0, viewY0, viewX1, viewY1]]}`, its faces the most typical first, each as one short array (its box and the box to show it by), shown by the first; `total` still counts faces, `stacks` the stacks and `stackBar` the bar two faces had to reach to stack, null until a run has finished; a stack that is suggested a name, from the mean of its faces' scores, is one entry among the suggested faces, with that `suggestion`), then the look-alikes together, then the faces not embedded yet, and last of all the boxes without a clear face (`last: true`, counted in `last`; see *The worst boxes last*); with suggested names; the faces of suggested people are left out and counted in `inSuggestedPeople`, and `suggestedPeople: true` adds what `faces.suggestedPeople` answers; `wait: false` answers at once with the best order there is and says in `ordering` whether a better one is on its way), `faces.suggestedPeople {scope?, wait?, restart?}` (the groups of at least 20 unnamed faces that seem to be one person nobody has named, with why there are none; see *Suggested people*), `faces.quality {id?, index?, restart?}` (how clear a photo's faces are, the limit under which a face is listed last, and how far measuring the faces scanned before is; read-only), `faces.setName {id?, index, name}`, `faces.nameFaces {faces: [{photo, index, name?}], name?}` (name many at once, a name each or one for all, one undo step), `faces.reject {faces: [{photo, index, name?}], name?, clearName?}` (reject a name for many faces, a name each or one for all, one undo step; `clearName` also clears the name of a face that is called the rejected name; replies `{rejected, cleared, skipped, photos}`, a face called the rejected name being left alone (counted in `skipped`) unless `clearName` is true; `faces.rank` marks each name a face rejected with `rejected: true`), `faces.removeBoxes {faces: [{photo, index}]}` (remove the face boxes of many faces, across photos and several on one photo, one undo step; replies `{removed, photos}`; boxes that are missing or are not faces are skipped), `faces.renamePerson {from, to, merge?}` (rename every in-library face of one person, or merge two when `merge` is true, one undo step) and `faces.evaluate`. `acknowledged` must be `true`: the caller has shown the user the terms and the user agreed. Installing makes the model the one in use and switches recognition on unless `activate` is `false`.

## Find Blemishes

Photo ▸ Find Blemishes (`spot.findBlemishes`) uses the installed detector's boxes and landmarks to look for small,
round, darker-or-redder spots on each face's skin and adds a heal spot on each, the way Find Dust Spots does for
sensor dust. Eyes, brows, nostrils and the mouth are cut out around the landmarks; faces narrower than 160 px in
the 1600 px analysis image get nothing, as do faces with more than 12 candidates (stubble, freckles and pores are
texture, not blemishes); at most six per face. It needs no model beyond the detector and never changes anything
without a spot you can see and delete (`crates/pipeline/src/blemish.rs`).
