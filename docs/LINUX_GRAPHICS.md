# Linux graphics: WebKitGTK, NVIDIA, and why the UI was slow

Tauri renders through **WebKitGTK** on Linux. WebKitGTK's DMABuf renderer has a long history of
failing on NVIDIA's proprietary driver — blank windows, flicker on resize, Wayland protocol
errors. Working around that badly costs the accelerated compositing path, which is what happened
here.

This document records what was measured, on what, and what the app now does about it. If you are
a player hitting a blank window or a sluggish UI, skip to
[Troubleshooting](#troubleshooting-for-players).

---

## The short version

The app used to force `WEBKIT_DISABLE_DMABUF_RENDERER=1` on **every** Linux machine. That cured
blank windows and cost **13× on compositing**: any animation, transition, modal or dropdown ran at
roughly 4 frames per second while the rest of the UI was fine.

The correct fix is one level cheaper on
[Tauri's ladder](https://v2.tauri.app/develop/debug/linux-graphics/): `__NV_DISABLE_EXPLICIT_SYNC=1`
cures the same crash **and keeps hardware acceleration**.

| | compositing p50 | p95 | dropped frames |
|---|---|---|---|
| `__NV_DISABLE_EXPLICIT_SYNC=1` (DMABuf **on**) | **17 ms / 16 ms** | 18 ms / 18 ms | 1 / 0 |
| `WEBKIT_DISABLE_DMABUF_RENDERER=1` (what shipped) | **224 ms / 372 ms** | 257 / 388 ms | 14 / 9 |
| nothing set | *app does not start* | — | — |

Two independent runs, shown as `run 1 / run 2`. Frame budget on this display is 16 ms (~63 Hz),
so 17 ms is a clean 60 fps and 224 ms is about 4.5 fps.

**WebKitGTK 2.54.2 fixed the startup crash itself**, so on Wayland the app no longer sets anything
from that version on. See [the WebKitGTK fix](#the-webkitgtk-fix).

---

## Test machine

| | |
|---|---|
| OS / session | Fedora 44, KDE Plasma 6, **Wayland** |
| GPUs | Intel HD 630 (`i915`, `/dev/dri/renderD128`) + **NVIDIA GTX 1060 Mobile** (`/dev/dri/renderD129`) — an Optimus laptop |
| NVIDIA driver | 580.173.02 (proprietary) |
| WebKitGTK | 2.52.5 |
| Displays | internal eDP (Intel) + external HDMI (NVIDIA), both connected |

Reproduce with `scripts/perf/run-matrix.sh`; the harness is `src/dev/benchUi.ts`.

---

## What was measured

`src/dev/benchUi.ts` runs three phases, chosen because they fail differently:

- **scroll** — layout and raster.
- **repaint** — many small repaints, by recolouring every visible control each frame.
- **composite** — transform and opacity only on a full-viewport layer. A working compositor
  handles this on the GPU without repainting anything, so it should be the *cheapest* phase.

That last phase is the whole diagnostic. **Only compositing collapsed** — a renderer that paints
fine but cannot composite is a renderer doing its compositing on the CPU, and that is exactly what
disabling the DMABuf renderer leaves you with.

> **Read the scroll and repaint columns with care.** In the run that produced the table below,
> both phases were weaker than intended: `phaseHover` (as it then was) dispatched synthetic
> pointer events, which cannot trigger CSS `:hover` in any engine, and the scroll phase could
> select a non-scrolling ancestor and silently record an idle baseline. Both are fixed in the
> harness now, but the numbers here predate the fix, so treat those two columns as *"nothing
> anomalous"* rather than as positive evidence that raster is healthy. **The composite column is
> unaffected** — it drives its own animation and needs no input — and it is where the 13× sits.
> Also note the benchmark runs on whatever screen is showing a few seconds after launch, in
> practice the main menu, so it compares configurations against each other rather than measuring
> the app's heaviest screens.

## Full results

| configuration | scroll p50 | hover p50 † | composite p50 | composite drop | outcome |
|---|---|---|---|---|---|
| `baseline` — nothing set | — | — | — | — | **`Error 71 (Protocol error) dispatching to Wayland display`**, app exits |
| `explicit-sync` — `__NV_DISABLE_EXPLICIT_SYNC=1` | 16 ms | 16 ms | **17 ms** | 1 | ✅ accelerated, stable |
| `render-intel` — `WEBKIT_WEB_RENDER_DEVICE_FILE=/dev/dri/renderD128` | — | — | — | — | Error 71, app exits |
| `disable-gbm` — `WEBKIT_DMABUF_RENDERER_DISABLE_GBM=1` | — | — | — | — | Error 71, app exits |
| `shipped` — `WEBKIT_DISABLE_DMABUF_RENDERER=1` | 16 ms | 16 ms | **224 ms** | 14 | ⚠️ stable, compositing on the CPU |

Figures are run 1. † The `hover` phase has since been replaced by `repaint` — see the note above;
its column, and `scroll`, carry no positive evidence in this run.

Not run: `force-shm`, `no-compositing`, `xwayland`, the second-display axis, and
`WEBKIT_DMABUF_RENDERER_BUFFER_FORMAT` (its accepted tokens were not established — a wrong value
is silently ignored with `Invalid format ... ignoring`, which would look like a result). The table
is therefore **not exhaustive**; it is enough to pick a default.

### Three things worth extracting

1. **The crash is real and the old workaround was load-bearing.** With nothing set, the app dies
   before painting. Whoever added `WEBKIT_DISABLE_DMABUF_RENDERER=1` was fixing a genuine bug.
   Simply deleting it would have regressed every NVIDIA user from "slow" to "broken".
2. **Pinning the render node does not help.** `WEBKIT_WEB_RENDER_DEVICE_FILE` pointed at the Intel
   iGPU still hits Error 71 — the protocol error comes from the Wayland/NVIDIA explicit-sync
   handshake, not from which GPU allocates buffers. Neither does `DISABLE_GBM`. Both were
   plausible on paper; both are dead ends here.
3. **Compositing is where the collapse is.** 224 ms against 17 ms for the same work is the one
   unambiguous signal in the table, and it explains why the app felt slow "everywhere" — every
   modal, dropdown, hover lift and page transition composites — while profiling the React side
   would have shown nothing wrong. Note this is a claim about compositing being *broken*, not a
   claim that raster is *healthy*: the two phases that would have shown raster problems were not
   measuring properly in this run (see the note above), so they rule nothing in or out.

---

## The WebKitGTK fix

Everything above was measured on WebKitGTK 2.52.5. WebKit has since fixed the Error 71 crash
([bug 324551](https://bugs.webkit.org/show_bug.cgi?id=324551),
[WebKit#75772](https://github.com/WebKit/WebKit/pull/75772)): on NVIDIA under Wayland it now creates
its GL context before the first frame. Its author reports 27 good starts out of 27 with the change
and 0 out of 9 without it, on a hybrid laptop under KWin. **2.54.2 is the first release that has
it**; 2.54.1 and the 2.52 series up to 2.52.5 don't.

Leaving explicit sync off is not free there either. One person with an NVIDIA card reports heavy
flicker with `__NV_DISABLE_EXPLICIT_SYNC=1` on 2.54.0
([bug 280210](https://bugs.webkit.org/show_bug.cgi?id=280210)).

What the fix does not cover:

- **X11.** A blank window on NVIDIA under X11 is a different bug
  ([bug 303811](https://bugs.webkit.org/show_bug.cgi?id=303811)), still open in December 2026.
- **The AppImage.** It brings its own WebKitGTK from the Ubuntu 22.04 machine that builds it,
  2.50.4 in December 2026, however new the player's own is. The `.deb` and the `.rpm` use the
  player's.

We have not measured the app itself on 2.54.2 or later yet. Until someone has, the fallback below
is what protects a machine the fix doesn't help.

---

## What the app does now

`src-tauri/src/platform/linux_graphics.rs`, before the webview is built. Profiles are selected
with the `OFM_GPU_PROFILE` environment variable:

| `OFM_GPU_PROFILE` | Behaviour |
|---|---|
| `auto` *(default)* | Detects the GPUs, the session and the WebKitGTK version. On NVIDIA, sets `__NV_DISABLE_EXPLICIT_SYNC=1` and leaves the DMABuf renderer **enabled**, except on Wayland with WebKitGTK 2.54.2 or later, where it sets **nothing**. On AMD/Intel-only machines, sets **nothing**. |
| `safe` | The old behaviour: `WEBKIT_DISABLE_DMABUF_RENDERER=1`. Slow, but starts on hardware where nothing else does. |
| `off` | Sets nothing at all. The measurement baseline. |

Rules the module keeps:

- **A variable you set yourself is never overridden.** `WEBKIT_DISABLE_DMABUF_RENDERER=0` is
  WebKitGTK's own opt-out (it compares the value against the string `0`), so clobbering it would
  silently ignore you.
- **Nothing is forced on hardware that never had the bug.** Previously every Linux machine, AMD
  and Intel included, was pushed onto CPU compositing.
- **The decision is logged at `Info`**, so a bug report arrives with the answer already in it.

Because `auto` keeps the DMABuf renderer on, it can pick a setting that does not start on some
machine. The app therefore records a failed start before creating the window and takes it back once
the UI is alive. After two failed starts in a row, `auto` moves on to the next setting: from nothing
to `__NV_DISABLE_EXPLICIT_SYNC=1` where it had left that out, and in the end to what `safe` does. It
stays on the first setting that starts until the game is updated, or until the machine gets another
list of settings to try, as when it moves from Wayland to X11. The record is written once the
single-instance check has accepted the launch
(a second launch exits there and records nothing), and still before the window exists.

That fallback only sees the **app** process dying. If only WebKit's web process dies, the window
stays up, white, and the launch counts as a success. That is how the AppImage failure below
looked.

---

## The AppImage white screen ([#281](https://github.com/openfootmanager/openfootmanager/issues/281))

A different failure from everything above: it is a packaging problem, not a renderer setting.

**Symptom.** The AppImage opens a white window and the terminal prints
`Could not create default EGL display: EGL_BAD_PARAMETER. Aborting...`. Seen on AMD under CachyOS,
reproduced on Fedora 44 with Mesa. The `.deb`, the `.rpm` and a dev build of the same commit are
fine.

**Cause.** Before `@tauri-apps/cli` 2.12, the AppImage carried its own `libwayland-client.so.0`,
taken from the Ubuntu 22.04 runner that built it. The AppImage's launcher puts its own libraries
first, so on the player's machine Mesa's EGL driver was linked against that old copy. Current
Mesa needs libwayland 1.23 or newer:

```text
$ LD_LIBRARY_PATH=squashfs-root/usr/lib ldd -r /usr/lib64/libEGL_mesa.so.0 | grep undefined
undefined symbol: wl_fixes_interface                 (/usr/lib64/libEGL_mesa.so.0)
undefined symbol: wl_display_create_queue_with_name  (/usr/lib64/libEGL_mesa.so.0)
undefined symbol: wl_display_dispatch_queue_timeout  (/usr/lib64/libEGL_mesa.so.0)
```

So glvnd could not load the Mesa driver at all, WebKit could not create an EGL display, and its
web process aborted. NVIDIA's proprietary EGL driver does not need those symbols, which is why the
NVIDIA machine this document was measured on never showed it.

The renderer settings `OFM_GPU_PROFILE=safe`, `WEBKIT_DISABLE_COMPOSITING_MODE=1` and
`LIBGL_ALWAYS_SOFTWARE=1` do not fix it: each still creates the EGL display and fails the same way.
`GDK_BACKEND` could not even be tried: the old AppImage's launcher overwrote it with `x11`.

**Fix.** `@tauri-apps/cli` 2.12 (tauri-bundler 2.10, upstream
[tauri#16062](https://github.com/tauri-apps/tauri/pull/16062)) packs AppImages with an updated
linuxdeploy. It no longer bundles `libwayland-client` and no longer forces `GDK_BACKEND=x11`. It
still bundles `libwayland-cursor`, `-egl` and `-server`, but Mesa's EGL driver resolves against
those old copies without a missing symbol. With only the client gone, the app starts on Mesa 26
under both X11 and native Wayland. Both release workflows run `scripts/check-appimage-libs.sh`,
which fails if `libwayland-client` turns up inside the AppImage again.

**Checking an AppImage by hand:**

```sh
./Openfoot.Manager_*_amd64.AppImage --appimage-extract >/dev/null
find squashfs-root -name 'libwayland-client*'  # must print nothing
LD_LIBRARY_PATH=squashfs-root/usr/lib ldd -r /usr/lib64/libEGL_mesa.so.0 | grep undefined  # must print nothing
```

The `ldd` path is `/usr/lib/libEGL_mesa.so.0` on Arch-based distributions.

---

## Troubleshooting for players

**You run the AppImage, the window is white, and the terminal says `EGL_BAD_PARAMETER`.**
That is the [AppImage packaging problem](#the-appimage-white-screen-281), and the profiles below
won't help. Update to a build made after the fix, or install the `.deb` or `.rpm` instead. To
run an older AppImage anyway, make it use your system's Wayland library:

```sh
LD_PRELOAD=/usr/lib64/libwayland-client.so.0 ./Openfoot.Manager_*_amd64.AppImage
```

(`/usr/lib/libwayland-client.so.0` on Arch-based distributions, and
`/usr/lib/x86_64-linux-gnu/libwayland-client.so.0` on Debian-based ones.)

**The window is blank, white, or the app closes immediately.**
Run it with the conservative profile:

```sh
OFM_GPU_PROFILE=safe openfootmanager
```

The UI will be noticeably less smooth, but it will start. Please open an issue with the log line
beginning `Linux graphics:` — that tells us exactly what was detected.

**The UI is sluggish — animations stutter, menus feel heavy.**
You are probably on the conservative path. The game moves itself there when the faster settings
each fail to start twice in a row, and it stays there until it has reason to think something changed — so if
those failures were a fluke (you closed the game quickly twice, or an unrelated crash), it can
be stuck for no good reason.

To send it back to the fast path right now, delete the file that records those failures:

```sh
rm "${XDG_CACHE_HOME:-$HOME/.cache}/openfootmanager/startup-failures"
```

It also clears itself whenever you update the game, so a wrong guess never outlives your current
version. The log line beginning `Linux graphics:` says which path was chosen and why.

**Neither works.** Last resort, disables accelerated compositing entirely:

```sh
WEBKIT_DISABLE_COMPOSITING_MODE=1 openfootmanager
```

---

## Notes for maintainers

- **`WEBKIT_DISABLE_DMABUF_RENDERER` no longer means what it used to.** It once selected
  WebKitGTK's WPE/X11 fallback renderer, which was still accelerated. That renderer was removed
  during the 2.43 cycle — the installed 2.52 library does not link `libwpe` at all — so today the
  variable drops you to CPU compositing. Advice written before 2024 that recommends it as a
  harmless fix is out of date.
- **WebKitGTK exposes far more knobs than the ecosystem discusses.** Visible with
  `strings /usr/lib64/libwebkit2gtk-4.1.so.0 | grep WEBKIT_`:
  `WEBKIT_DMABUF_RENDERER_DISABLE_GBM`, `WEBKIT_DMABUF_RENDERER_FORCE_SHM`,
  `WEBKIT_DMABUF_RENDERER_BUFFER_FORMAT`, `WEBKIT_WEB_RENDER_DEVICE_FILE`,
  `WEBKIT_SKIA_ENABLE_CPU_RENDERING`, `WEBKIT_SKIA_{CPU,GPU}_PAINTING_THREADS`,
  `WEBKIT_FORCE_COMPOSITING_MODE`, `WEBKIT_FORCE_VBLANK_TIMER`. None of them helped here, but
  they are the search space for the next machine that misbehaves.
- **The default is chosen from one machine.** Everything above is a single GPU, one driver
  (580.173.02), one compositor (KWin/Wayland) and one WebKitGTK (2.52.5).
  `__NV_DISABLE_EXPLICIT_SYNC=1` turns off the mechanism Wayland compositors use to avoid
  frame-pacing glitches on NVIDIA; Tauri describes it as "often" free, which is a weaker claim
  than "always". It is clearly better *here* than CPU compositing, and that is the comparison the
  default turns on — but if you are on newer hardware or a newer driver, re-run the matrix rather
  than trusting this table. The cost of the default being wrong elsewhere is an app that does not
  start, which the startup marker catches and downgrades on the next launch.
- **This is not a kernel problem** and there is nothing to send upstream to Linux. The layers with
  agency are the app's env-var policy, packaging, and bug reports to WebKitGTK and Tauri.
- **Re-run the matrix after any WebKitGTK or NVIDIA driver update.** The right default is a
  moving target; `scripts/perf/run-matrix.sh` exists so that re-checking is cheap.
