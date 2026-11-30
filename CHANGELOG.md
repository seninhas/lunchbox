# Changelog

What changed in this fork, newest first. Each entry gives the problem, the fix, the
evidence from runs on the test PC, and whether it has been checked in game.

Test PC: RTX 5070 Ti 16 GB, Ryzen 7 9800X3D, 32 GB RAM, Series X profile at 1440p with
DLSS Quality, launched with `Play-MyRig.cmd`.

## 2026-11-30

### Open

- **Raw twins off 16 bytes get a copy of their own bytes** (`descriptor/host.rs`,
  `VICTORY_TWIN_HOME=1`, off). A view whose raw twin would not begin on 16 bytes had that twin
  left null on every card but AMD's: 665 to 676 a frame in run V, all null, so shaders that read
  such a view raw (byte and 16-bit loads) read zeros. With the switch the view gets a copy of its
  own bytes, as views off their elements already do, and its twin begins at the copy's start.
  Idea from VKtory's `exact.rs`. Unverified on the test PC: watch the "raw twins ... null"
  count fall to near 0, the "own bytes" copies line, fps, and geometry.

- **From foxhound** (`victory-shader`, `host.rs`). None checked on the test PC.
  - **Water on 32-lane cards** (`VICTORY_WATER_ALL_WRITE`, `VICTORY_WATER_LOCAL_PLAIN`, both on;
    `=0` as before): every lane of the water's tiled light programs stores the tile's column, and
    tiles with local lights go to the plain list, whose program ends. Replayed in foxhound
    (boat scene, RTX 4070 SUPER): the dark blocks on the water gone, the frame 55.6 to 45.9 ms
    on the card.
  - **The fourth particle emitter from models widened** (`_AttachMesh`, 407eca669212d400): its
    dispatches were dropped every frame on 32-lane cards.
  - **Exact float forms on NVIDIA** (`VICTORY_HOST_FLOAT=23`, off): max/min/med3 and the legacy
    products as the host's own operations, checked bit for bit on the card by a test. In
    foxhound's replays the title's pipelines 50.7 to 40.3 ms in two of four, no change in the
    other two.

- **Upstream fixes from the 30 Nov sweep** (`descriptor/host.rs`, `host/send.rs`, `shadow.rs`,
  `resource.rs`). None checked on the test PC.
  - **Remapped-range history compacted once in a while** (`VICTORY_REMAP_SLACK`, on; `=0` as
    before). Once its 32,768 ranges were full, every new range sorted and joined all the
    unpublished ones under the lock the title's threads, the landing threads and the texture
    pass share. It may now grow by half before compacting back. Upstream (#3650, #3877):
    7.3 to 0.05 ms a frame on the landing thread, +4.2 % fps in an in-game A/B.
  - **Remapped slots a table read lately are queued with a grace** (`VICTORY_REMAP_TABLED_GRACE=1`,
    off). Without it they are left to their draw and never looked at again if only an indexed
    read comes back: old texels (upstream #3551).
  - **Send memory past what is kept is made at its own size**, not the next power of two
    (a 2.1 GB world-load submission asked for 4 GiB; upstream #3729). Spares stay largest
    first when one is taken (#3947).
  - **A buffer's watch state only goes up** (`Shadow::update_free`): a plain store could take
    a range found guarded by another thread back to watched (#3947).
  - **A streamed-out texture let go forgets its last use**, as the other let-go paths do (#3531).

## 2026-11-29

### Open

- **Our D3D12 memory alive, by where it was made** (`alive.rs`; diagnostics). Unverified on
  the test PC.
  - **Why:** in run V, 13.0 GB of write-combined memory at host addresses and 9.0 GB of
    private memory were not split by any counter. The layer counted what it had made
    (upload buffers 8.4 GB, shared 11.6 GB, card 58.5 GB since the start), not what was
    still alive.
  - **What:** every committed buffer the host makes (upload, write-back upload, shared,
    mapped card, card, readback), every host texture, and the pool's blocks are counted
    while they live, by the line of code that asked for them and by kind of memory. A
    private-data object of ours is released with each one and takes it off the count.
    Every 10 s, a line gives the totals by kind and the 25 places that hold the most.
  - **Switch:** on in diagnostics builds (`VICTORY_ALIVE_BYTES=0` turns it off); release
    builds with `VICTORY_ALIVE_BYTES=1`.
  - **What to check:** the "our D3D12 memory alive" line next to the memory map: how much
    of the 13 GB write-combined memory it accounts for, and which places hold it.

- **Back watch: which shader-written buffers the CPU never touches** (`backwatch.rs`,
  `shadow.rs`). Off by default; unverified on the test PC.
  - **Why:** another developer reports the gap to 30 fps in the city is the copy-back of
    what shaders write into title buffers, and that the title never reads most of it.
    Of 105 buffers they watched, 64 were never touched after startup, including the ones
    carrying most of the copy-back. With the copy-back off, the city held 30 fps.
  - **Where main stands:** `VICTORY_WC_NO_BACK=1` (on in `victory play`) already leaves
    write-combined buffers of 1 MiB or more on the card. The other buffers are still
    copied back, and nothing says whether the CPU reads them.
  - **Detector (`VICTORY_BACK_WATCH=1`):** twice a second each buffer shaders write (64 KiB
    or more, `VICTORY_BACK_WATCH_MIN_KB`) has its pages taken out of the working set and
    then asked about. A page that came back was touched; pages our own copy-back wrote
    are left out. No protection changes and no data moves. Every 10 s a line gives the
    MB a second declared written in untouched, skipped and in-use buffers, plus the 12
    buffers that took the most. A buffer touched in 3 checks is no longer watched.
  - **Switch (`VICTORY_UNREAD_NO_BACK=1`, turns the detector on too):** a buffer untouched
    for 40 checks in a row (20 s, `VICTORY_UNREAD_NO_BACK_AFTER`) is no longer copied back.
    If it is touched later, its copy-back comes back for good and a warning names it.
  - **Risk:** a touch is seen up to half a second late, so a read in that time gets older
    bytes, and what shaders wrote while the copy-back was off reaches title memory only
    when they write it again. A page the CPU writes goes up whole and takes back what
    shaders wrote in it. These are the same risks `VICTORY_WC_NO_BACK` takes.
  - **What to check:** a run with `VICTORY_BACK_WATCH=1` alone first, to see how many MB
    a second go to untouched buffers. If that is large, a run with
    `VICTORY_UNREAD_NO_BACK=1`, comparing fps and looking for stale-data glitches
    (flicker, wrong exposure, black cutscenes) and fall-back warnings.

- **Upstream CPU hot-path batch** (`watch.rs`, `shadow.rs`, `texture.rs`,
  `descriptor/host.rs`; upstream #2971, #2854, #2834, #2814, #2795, #2604, #2530, #2607).
  Unverified on the test PC.
  - **Problem:** in run U the layer sat near 30 fps or lower in busy scenes (montage
    5 to 15 fps, boat 11 to 16 fps). Much of the frame goes to tracking the title's
    writes to memory and copying changed pages to the card.
  - **Fix:** eight upstream changes to that path, ported as they are:
    - written page parts are joined into copy runs;
    - split write-watch retries stay inside their merged range;
    - ranges the kernel refused are not asked about again (`VICTORY_REFUSED_KEEP`);
    - the fault-ask wait spins briefly before it yields;
    - a texture refresh checks for newer writes without copying page records;
    - `ask_once` takes a single pass;
    - the shadow refresh drops repeated locks, allocations and per-page counter churn;
    - unpublished RemapQueue bursts are compacted.
  - **Left out:** #2116 (an SSE2 copy for Zen 2; the test PC is Zen 5) and #2509
    (parallel small copies, which conflicts with our `host/send.rs`).
  - **What to check:** an A/B against main in the same scenes: fps in the montage and
    on the boat, frame time, no new hang, and no stale or corrupt textures.

- **Preload: a short list of used pipelines no longer skips the full warm-up**
  (`apps/victory/src/warm.rs`; upstream #3156). Unverified on the test PC.
  - **Problem:** when an earlier run left a list of pipelines it used, the preload built
    only those. A run that ended early leaves a short list, so the next run skips the
    full warm-up and builds the rest during play, which shows as stutter and low fps in
    busy scenes such as the montage.
  - **Fix:** the used list replaces the full warm-up only when it holds at least 1,000
    pipelines (`VICTORY_PRELOAD_USED_MIN` sets the number). A shorter list falls back to
    every known pipeline. `--used` still skips the full warm-up.
  - **What to check:** the preload line in the log says which list it used, and the
    montage shows fewer pipeline builds during play.
  - **CI:** two timing tests that failed now and then, in code this change does not touch,
    are made reliable. The range-lock read test runs alone in a child process, since
    other tests' whole-memory remappings refused its reads. The shared-scratch test holds
    its flight on the card behind a fence until the pass is sent, so the fill count no
    longer depends on how fast the card finishes the copies.

### Merged after run T

Run T (#23, #24 and #25 together): COPY_DEST errors 0, no hang, clean close, no
"compile put off" refusals. #23's follow-up and #26 go into run U.

- **#23 Card copies of title buffers put back in COMMON after a copy** (`host/place.rs`).
  - **Run T:** COPY_DEST errors went from 203,397 to 0, with no hang and a clean close.
    It left about 7,200 new mismatches on the same buffers, fixed below; run U checks
    the fix.
  - **Problem:** run S traced all 203,397 debug-layer COPY_DEST errors to "title buffer ...
    on the card": 121,848 at a root shader-resource read and 81,549 at a copy that reads
    the buffer, later in the same list than a copy that wrote it.
  - **Cause:** `place_copy` writes those buffers mid-list and, on its default path (no
    `VICTORY_NARROW_BARRIERS`), orders the copy only with global enhanced barriers. Those
    do not change a buffer's legacy state, so the copy's implicit promotion from COMMON
    to COPY_DEST stays for the rest of the list.
  - **Fix:** after the copy, a legacy transition COPY_DEST to COMMON on the destination,
    so later reads promote it again. When the source is the same buffer, it also goes
    from COPY_SOURCE to COPY_DEST between its two copies. The global barriers stay as
    they were, and the narrowed path is unchanged. `VICTORY_PLACE_COMMON=0` turns it off.
  - **Follow-up:** run T showed 7,245 copies into a buffer the debug layer held promoted
    to COPY_SOURCE by an earlier read in the same list, and 7,233 transitions that took
    it for COPY_DEST. The list now notes the card copies its own copies read. A copy
    into one of those goes behind a COPY_SOURCE to COPY_DEST transition first.
  - **What to check:** the debug layer's error count with `VICTORY_D3D12_DEBUG=1` (0
    COPY_DEST, and none of the 0x800 COPY_SOURCE mismatches), plus no hang and a clean
    close.
- **#24 Compile memory admission off by default** (`compilemem.rs`; upstream #3347).
  - **Problem:** upstream found that on a 32 GB PC (RTX 5080) the title commits some
    25 GB in the world, so the commit Windows can still promise sits near 1.5 GB, under
    the guard's 4 GB floor. Every driver compile was then put off, the recording threads
    waited up to a second for each, and frames took 5 to 10 s (0.1 to 0.2 fps) where an
    earlier build ran at 25 fps. The test PC has 32 GB too.
  - **Change:** the admission is off unless `VICTORY_COMPILE_MEMORY=1`. Compiles are
    still measured and logged.
  - **Run T (test PC):** no "compile put off" refusals.
- **#25 Explicit LOD kept in 2D array gathers** (`victory-shader` `lower.rs`; upstream
  #3369).
  - **Problem:** a gather from a 2D array texture with an explicit level read its four
    texels from level 0, and the array layer could be lost. NVIDIA and WARP also rounded
    slice ties differently.
  - **Fix:** read the four texels from the requested level, keep the layer in each load,
    and resolve slice ties explicitly after clamping. New GPU readback tests cover mips,
    layers, offsets, A16 and NSA. The test harness got a 2D array view.
  - In run T with #23 and #24; nothing reported against it.
- **#26 0x1c8 render state decoder** (`loose_state.rs`, `device.rs`; after lobomfz,
  VIctory-xmem 109cdb56). Diagnostics only; nothing is made from it yet.
  - **What it is:** decodes the register header of the title's 0x1c8 graphics pipeline
    descriptions into blend, rasterizer, depth and stencil state, colour exports, and what
    the pixel and vertex stages read and write. Header offsets and the blend proof are
    lobomfz's; every field was checked again against AMD's public GFX10 layouts.
  - **Beyond lobomfz's decoder:** it lists every reason a state has no D3D12 counterpart,
    not only the first. It decodes wireframe, polygon offset only where enabled, depth-only
    passes, logic ops, the stencil reference, pixel shader depth, stencil and coverage
    exports, discard, conservative depth, interpolation modes and system values, per-input
    flat and default settings, vertex point size and RT and viewport index outputs, export
    formats, and a target-mask check. It also handles the 0x54 shift of primitive (NGG)
    pipelines.
  - **Use:** in a diagnostics build with
    `VICTORY_DECODE_1C8=1`, the first 16 calls and every power of two after log the decoded
    state and a running count of the reasons. 11 unit tests. It is in victory-gpu, so
    shader caches are not rebuilt.

### Merged after run Q

Run Q (#14 to #19 with `VICTORY_STAND_IN_ALPHA=0`): the montage was textured, no hang,
stable 10 s after the boat. Play-MyRig now sets `VICTORY_STAND_IN_ALPHA=0` by itself (#20).

- **#14 First texture uploads admitted when their missing tiles fit** (`resource.rs`,
  `tiles.rs`, `shadow.rs`; upstream #2986 and #2940).
  - **Problem:** textures missing in the iguana and car montage with the budget full at
    12.3 GB and 14,000 to 18,000 new textures asked for every 5 s.
  - **Fix:** count only tiles actually given, admit a first upload whose missing tiles
    fit, map the packed tail and coarse mips before level 0, and credit free pool block
    space up to the real budget margin.
- **#15 Busy slots kept on eviction; no address-space walk in release** (`resource.rs`,
  `procmem.rs`; upstream #2877). `VICTORY_PROCESS_MEMORY=1` turns the walk back on.
- **#16 card_steps speedups** (`host/card_steps.rs`, `descriptor.rs`; upstream #2812 from
  foxhound PR #36). Pruned dependency scans and batched constant slot writes.
  - **Run P** (#14 to #16 together, `claude/run-p-88xwlx`): stable, median 27.1 fps,
    slowest 5% at 20.5, no hang. People in the montage are textured now; the bushes and
    trees around the motel sign are still white shards. The texture room was full in 16%
    of checks.
- **#17 Stand-in alpha for textures not there yet** (`descriptor/host.rs`).
  - **Problem:** a texture with no host copy yet (the room full, or its first upload
    still running) is shown as a 1x1 gray stand-in at half alpha. An alpha-tested leaf
    passes its test at half, so it is drawn as a flat gray card that the sun makes white.
  - **Fix:** `VICTORY_STAND_IN_ALPHA` (0 to 255, 128 as before unless set). At 0 such
    leaves are left out until their texture comes.
- **#18 Explicit-LOD samples with offsets** (`victory-shader` `lower.rs`; upstream #3168).
  `image_sample_l_o` was not translated, so a shader using it was refused. It is now.
- **#19 Sampled wakes keep to their heap** (`descriptor.rs`, `sampled.rs`; upstream #3124).
  A wake for a slot that sampled eviction put back carries its heap's id, so a new heap
  at a reused address is not woken in its place.
- **#21 Buffers named for the debug layer** (`host.rs`). Diagnostics only. Merged.
  - **Problem:** the 0x400 COPY_DEST errors (127,392 in run G) name buffers only by
    address, so it is not clear which buffers the copy in `host/place.rs` `place_copy`
    and the root shader-resource read in the same list are about. The names the layer
    already gives its buffers ("title memory ...", "list scratch ...") were set only with
    device-removed data on.
  - **Change:** with `VICTORY_D3D12_DEBUG=1` in a diagnostics build, they are set too.
    No barrier changes. Release builds are unchanged.
- **#22 Play-MyRig turns on the texture queue index** (`scripts/play-rig.ps1`). Merged.
  - **Problem:** every pass over the texture queue scans all 25,000 to 33,000 queued
    slots under its lock, even when few of them are due.
  - **Change:** Play-MyRig sets `VICTORY_DUE_INDEX=1`, which keeps the same queue entries
    grouped by the frame they are due and visits only those due. It was already in the
    code, off by default. Upstream's A/B on an RTX 3060 12 GB: the time held taking the
    due slots per 5 s fell from 75 to 41 ms median, and the longest frame from 641 to
    269 ms. `-Set VICTORY_DUE_INDEX=0` turns it off. Not yet run on the test PC.
  - **Source:** a research write-up (2026-11-29) said the queue was a `BTreeMap` and was
    the main lock stall. On main it is already a flat array of 32-byte entries, so the
    rewrite it proposed is not needed; the index is the part that still applies.
  - **Checked and not taken from the same write-up:** its pool fix for levels on demand
    (main already keeps reserved textures out of the pool), scatter-map coalescing (main
    already maps one view per run of consecutive pages), and its barrier and BAR steps
    (#10 did not help; run B showed no gain from BAR). What it did not say: with
    `VICTORY_LEVELS_ON_DEMAND=1`, `held_only()` turns off for every texture, so textures
    are uploaded whole from level 0. That is the likely reason for the larger uploads,
    and why levels on demand stays off on this card.

### Not merged

- **#13 Upstream hotfixes** (8 commits from trustno1-coder main since 829188e). **Closed.**
  - **Tried:** 393,216 dynamic descriptor slots, render-target aliasing off, the plain
    next-fit slot scan, idle list trimming and scratch release at landing, wave64 folding
    off, the 1440p UI pool, pad record and replay.
  - **Evidence:** in runs H to O it hung the GPU at the plane and in the car montage, and
    victory.exe could not be closed. #14 and #16 were cleared in that bisect, as were the
    scratch-release and dynamic-slot switches on their own. Restoring its other switches
    gave a white screen. Its prompt change also hid the keyboard prompts.

- **#10 Card-memory copies no longer left in COPY_DEST** (`host.rs`, `host/send.rs`). **Draft:
  did not fix it.**
  - **Problem:** the debug layer logged 0x400 (COPY_DEST) errors: about 190,000 in run E,
    as root shader resource and copy source.
  - **Fix tried:** move the prelude's `shadow.buffer` to COMMON when no hash pass reads it.
  - **Evidence:** run G still had 127,392 such errors in 301 s, against 189,524 in 338 s in
    run E, the same rate within noise. Of those, 70,855 are "promoted from COMMON state",
    meaning a copy and then a root SRV read in the same list with no barrier between, and
    56,537 are "assumed at first use". So the cross-list prelude case isn't the source.
    The real fix is a barrier between a copy and a root-view read within one list.

### Merged

- **#11 Play-MyRig turns on sampled-texture eviction for 16 GB cards** (`scripts/play-rig.ps1`).
  - **Problem:** eviction freed nothing. About 18,600 of 47,000 idle textures were held by
    slots that shaders pick by index, so the texture room filled up and new textures waited.
  - **Fix:** `VICTORY_SAMPLED_EVICT=1` on cards of 16 GB or less, in the launcher only.
    `play.rs` keeps it off because of the foliage flicker seen on 2026-11-28.
    `-Set VICTORY_SAMPLED_EVICT=0` turns it off.
  - **Evidence** (run B without, run F with):

    | | Run B (without) | Run F (with) |
    |---|---|---|
    | Texture queue full | 144 of 162 checks | 17 of 141 checks |
    | Slowest 5% of seconds | 7.1 fps | 20.8 fps |
    | Seconds under 10 fps | 71 | 0 |

    Run B was on 4b0fd6a and run F on e5d3fa3 plus #9, so not all of the gain comes from
    this switch.
  - **In game:** yes. Run F was called a notable improvement. Watch foliage for flicker.
- **#9 Depth texture asked for its state at every draw** (`draw.rs`).
  - **Problem:** a cached `last_depth_state` skipped the transition after something else
    had moved the depth texture to a shader-read state.
  - **Evidence:** 1,061,665 "Resource state (0xC0) is invalid for use as a depth-read"
    messages in run D.
  - **In game:** yes. Run E had **0** of these messages, and run G had 20 depth-related
    `DrawInstanced` errors against 1.06 million before.
- **#8 Finer windows over title memory on 32 GB PCs, and opt-in best fit for the texture
  pool** (`shadow.rs`, `pool.rs`, `docs/research/allocators.md`).
  - **Fix:** `VICTORY_WINDOW_KB=1024` and `VICTORY_WINDOW_TAILS=1` become the default at
    32 GiB of RAM or less.
  - **Evidence:** on a 16 GB PC this cut windows from 3,400 to 2,598 MB, and the slowest
    tenth of seconds went from 3.7 to 11.9 fps. `VICTORY_POOL_FIT=best` stays off until
    the pool stats show a gain.
  - **Also:** fixes the racy `xasync` terminate test.
  - **In game:** not yet on 32 GB.

- **#7 Texture copies between different BC formats are left out** (`list.rs`).
  - **Problem:** run B crashed because a host command list failed to Close
    (0x80070057). The debug layer showed a `CopyTextureRegion` from BC3_TYPELESS into
    BC7_TYPELESS, which D3D12 refuses. It reproduced twice at the same spot.
  - **Fix:** such copies are skipped, logged, and counted in `BC_CLASHES`.
  - **In game:** yes. Run D got past the crash point and finished. The skipped texture
    keeps its old contents. Routing these copies through a buffer is a planned follow-up.
- **#6 Upstream fixes for lists the driver refuses at Close** (`draw.rs`, `list.rs`,
  `list/thin.rs`, `pipeline/host.rs`).
  - **Fix:** ported from trustno1-coder/VIctory-NVIDIA:
    - #2305: clear the host-list binding tracking when the list or its epoch changes;
    - #2395: drop depth-stencil clears with no flags;
    - #2531: clamp `NumRenderTargets` and clear unused `RTFormats`.
  - **Evidence:** these weren't the cause of run B's crash (#7 was), but they fix real
    ways to hit the same error.
  - **In game:** in builds since run D.
- **#5 Four upstream memory and pipeline-wait fixes** (`memguard.rs`, `residency.rs`,
  `pipeline/*`, `apps/victory`).
  - **Fix:** ported from trustno1-coder/VIctory-NVIDIA:
    - #2392: the memory guard counts pagefile growth as commit left;
    - #2508: pipeline workers are capped at 8 on 32 GB PCs;
    - #2743: a deferred compile isn't counted as refused;
    - #2580: compute and full-screen compile waits are capped at 50 ms, and compute
      pipelines build on their own thread.
  - **In game:** in builds since run D.
- **#4 Out-of-memory pipeline compiles pause instead of failing for the run**
  (`pipeline/make.rs`, `pipeline/refused.rs`, `memguard.rs`).
  - **Problem:** in the 17:02 run, 580 pipelines were refused for good with 0x8007000e,
    and more than 16,384 compiles were deferred. Private memory reached 30.2 GB with
    0.1 GB of commit free, frames took 5 to 10 s, and the run ended in an AppHang.
  - **Fix:**
    - the driver's E_OUTOFMEMORY becomes a pause;
    - waits end on paused pipelines;
    - retries back off from 1 s to 16 s.
  - **In game:** yes. Run A had a median of 26.3 fps against 2 fps before, 0
    out-of-memory errors, 26 of 313 s under 10 fps, and closed normally. The page-file
    and HAGS changes below were part of that run too.
- **#3 CI fixes** (tests and `heap_sites/frame_users.rs`).
  - **Fix:**
    - the five shader GPU tests skip when no GPU is present;
    - the bcpack reference oracle reads BC7 indices as the decoder does;
    - the test-only `TESTED` offset table is written in decimal so the asset-policy
      check passes.
- **#2 Clippy and the diagnostics build are clean.** Warning fixes across the
  workspace, the `--all-features` build compiles, and `rust-version` is 1.89.
- **#1 Non-temporal AVX2 copies into CPU-cached send memory** (`host/send.rs`).
  - **Fix:** with `VICTORY_SEND_WB=1`, copies of 4 KiB or more skip the CPU cache, to
    protect the 9800X3D's L3. It is off by default. Ported from foxhound v0.8.1.
  - **Also:** ports the card_steps test fix from upstream #2486.
  - **In game:** not measured yet.

### Settings on the test PC (not in the repo)

- **Page file:** 7.7 GB before, which put the commit limit at 38.9 GB. It is now 32 GB,
  growing to 64 GB, on C:, and the commit limit is 63.4 GB after a restart. This
  together with #4 ended the commit wall.
- **Hardware-accelerated GPU scheduling (HAGS):** turned on. With it on, `Play-MyRig`
  also enables 2x frame generation and 84% texture room.
- **Resizable BAR:** already on (16 GB BAR1, PCIe 5 x16). The bus test measured CPU
  writes into BAR at 31.5 GB/s.
- **Pipeline preload:** after a long session, run `victory.exe preload` (or PRELOAD
  SHADERS in the F1 menu). A second preload grew the library from 1,684 to 2,383
  pipelines.
- **Memory switches** (`VICTORY_WINDOWS_BAR_MB=2048`, `VICTORY_SEND_BAR=1`,
  `VICTORY_WC_BAR=1`, `VICTORY_RESIDENCY_HIGH=1`): run B with them had a 26.2 fps median
  against 26.3 in run A, and went further into the game. They are not defaults.
