//! Three measurements that size the memory redesign options of 30 Nov 2026
//! (the project's memory doc, "Redesign options"), before any of them is
//! built. Measurements, not checks: ignored by default, no title files, a
//! device queue of their own. Run each alone, with nothing else on the card:
//!
//! ```text
//! cargo test -p victory-gpu --release --lib host::sizing -- --ignored --nocapture --test-threads=1
//! ```
//!
//! Why: in run W1 our own D3D12 memory in the PC's RAM was about 5 GB of
//! some 27 GB private (`crate::alive`). The rest is the driver's, held for
//! the objects the translation makes: host lists and their allocators
//! (1,580 alive; W2's lazy lists and 10 s trim gave back about 4 MB of
//! commit a list), pipelines (51,513 in all in W1), and copies. What one of
//! each costs on this driver is not known, and that number decides which
//! option is worth building.
//!
//! - [`allocators_keep_what_they_recorded`]: the driver memory a command
//!   allocator keeps after its list ran, after a reset, and after a small
//!   recording, against a ring of a few allocators doing the same work
//!   (option 1, bounded command memory).
//! - [`a_flat_tiled_image_of_title_memory`]: a reserved buffer of tens of
//!   GB, the cost of mapping 64 KiB tiles in it the way title pages are
//!   scattered, and whether one heap tile mapped at two places reads the
//!   same bytes at both (option 2, one card-side image of title memory).
//! - [`pipelines_cost_the_driver`]: the private memory a compute pipeline
//!   keeps in the driver, by the size of its shader (option 3, a budget for
//!   driver objects).
//!
//! Each prints its figures as lines that start with `sizing:`; the sizes are
//! set by `VICTORY_SIZING_*` (below), so a run can be made smaller.

use super::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

const MB: f64 = (1u64 << 20) as f64;
/// A tile of a reserved buffer.
const TILE: u64 = 64 << 10;

/// A whole number from `name`, or `default`.
fn knob(name: &str, default: u64) -> u64 {
    std::env::var(name).ok().and_then(|v| v.trim().parse().ok()).unwrap_or(default)
}

/// The process's private bytes now, and the PC's memory the card shares in
/// use (DXGI's non-local group).
fn memory(host: &Host) -> (u64, u64) {
    let shared = host.video_memory_groups().map_or(0, |g| g[1][1]);
    (crate::compilemem::process_memory().private, shared)
}

/// What changed since `before`, said as MB, with `per` the count it is
/// shared among (0: not shared).
fn said(what: &str, host: &Host, before: (u64, u64), per: u64) -> (u64, u64) {
    let now = memory(host);
    let private = now.0 as f64 - before.0 as f64;
    let shared = now.1 as f64 - before.1 as f64;
    if per > 0 {
        eprintln!(
            "sizing: {what}: private {:+.1} MB ({:+.3} MB each of {per}), the card's shared memory {:+.1} MB",
            private / MB,
            private / MB / per as f64,
            shared / MB
        );
    } else {
        eprintln!("sizing: {what}: private {:+.1} MB, the card's shared memory {:+.1} MB", private / MB, shared / MB);
    }
    now
}

/// A queue of our own and a fence to wait on it.
struct Line {
    queue: ID3D12CommandQueue,
    fence: ID3D12Fence,
    event: HANDLE,
    sent: u64,
}

impl Line {
    fn new(device: &ID3D12Device, kind: D3D12_COMMAND_LIST_TYPE) -> windows::core::Result<Line> {
        // SAFETY: plain object creation on a live device.
        unsafe {
            Ok(Line {
                queue: device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: kind, ..Default::default() })?,
                fence: device.CreateFence(0, D3D12_FENCE_FLAG_NONE)?,
                event: CreateEventW(None, false, false, None)?,
                sent: 0,
            })
        }
    }

    /// Signals the next value and returns it.
    fn signal(&mut self) -> windows::core::Result<u64> {
        self.sent += 1;
        // SAFETY: this line's own queue and fence.
        unsafe { self.queue.Signal(&self.fence, self.sent)? };
        Ok(self.sent)
    }

    /// Waits until the queue has passed `value`; an error if the device is
    /// gone.
    fn wait(&self, value: u64) -> windows::core::Result<()> {
        // SAFETY: this line's own fence and event.
        unsafe {
            if self.fence.GetCompletedValue() < value {
                self.fence.SetEventOnCompletion(value, self.event)?;
                WaitForSingleObject(self.event, 60_000);
            }
            if self.fence.GetCompletedValue() == u64::MAX {
                return Err(windows::core::Error::empty());
            }
        }
        Ok(())
    }

    fn idle(&mut self) -> windows::core::Result<()> {
        let value = self.signal()?;
        self.wait(value)
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        let _ = self.idle();
        // SAFETY: this line's own event.
        unsafe {
            let _ = windows::Win32::Foundation::CloseHandle(self.event);
        }
    }
}

const EMPTY: &str = r#"
#define RS "RootConstants(num32BitConstants=32, b0)"
cbuffer c : register(b0) { uint4 v[8]; };
[RootSignature(RS)]
[numthreads(1, 1, 1)]
void main() {}
"#;

/// Records `commands` pairs of 32 root constants and a dispatch of one group
/// into `list`, which `allocator` backs: what a title list of some size
/// leaves in an allocator.
fn record(
    list: &ID3D12GraphicsCommandList,
    allocator: &ID3D12CommandAllocator,
    root: &ID3D12RootSignature,
    pipeline: &ID3D12PipelineState,
    commands: u64,
) -> windows::core::Result<()> {
    let constants = [0x5a5a_5a5au32; 32];
    // SAFETY: a closed list whose allocator ran nothing still in flight
    // (the callers wait), live root signature and pipeline, and 32 constants.
    unsafe {
        list.Reset(allocator, None)?;
        list.SetComputeRootSignature(root);
        list.SetPipelineState(pipeline);
        for i in 0..commands {
            let mut c = constants;
            c[0] = i as u32;
            list.SetComputeRoot32BitConstants(0, 32, c.as_ptr().cast(), 0);
            list.Dispatch(1, 1, 1);
        }
        list.Close()
    }
}

/// Option 1. How much the driver keeps for an allocator that recorded a
/// list of title size, and whether a reset or a later small recording gives
/// it back; then the same recordings through a ring of a few allocators.
///
/// `VICTORY_SIZING_LISTS` (1600, as many as run W1 kept alive) lists of
/// `VICTORY_SIZING_COMMANDS` (12000) pairs each, a ring of
/// `VICTORY_SIZING_RING` (48) allocators.
#[test]
#[ignore = "a measurement on the card: run it by name with --ignored --nocapture"]
fn allocators_keep_what_they_recorded() {
    let Some(host) = host() else {
        eprintln!("no host GPU");
        return;
    };
    if let Err(e) = allocators(host) {
        eprintln!("sizing: allocators failed: {e}");
    }
}

fn allocators(host: &Host) -> windows::core::Result<()> {
    let lists = knob("VICTORY_SIZING_LISTS", 1600).max(1);
    let commands = knob("VICTORY_SIZING_COMMANDS", 12_000);
    let ring = knob("VICTORY_SIZING_RING", 48).clamp(1, lists);
    let device = &host.device;
    let code = compile(EMPTY, windows::core::s!("main"), windows::core::s!("cs_5_1"))?;
    let mut line = Line::new(device, D3D12_COMMAND_LIST_TYPE_DIRECT)?;
    // SAFETY: plain object creation; the shader's bytes hold its root
    // signature.
    let (root, pipeline) = unsafe {
        let root: ID3D12RootSignature = device.CreateRootSignature(0, &code)?;
        let pipeline: ID3D12PipelineState = device.CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: std::mem::transmute_copy(&root),
            CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
            ..Default::default()
        })?;
        (root, pipeline)
    };
    eprintln!("sizing: allocators: {lists} lists of {commands} constant-and-dispatch pairs each, a ring of {ring}");
    let start = memory(host);
    let mut held: Vec<(ID3D12CommandAllocator, ID3D12GraphicsCommandList)> = Vec::with_capacity(lists as usize);
    let began = std::time::Instant::now();
    // One list after another, each kept with its allocator; every 100 the
    // memory so far, and at the first failure where it stopped (run W's
    // first try ran out of memory here, at a count it did not say).
    let one = |held: &mut Vec<(ID3D12CommandAllocator, ID3D12GraphicsCommandList)>, queue: &ID3D12CommandQueue| -> windows::core::Result<()> {
        // SAFETY: plain object creation; a new list is open and is closed
        // before `record` resets it.
        let (allocator, list) = unsafe {
            let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)?;
            let list: ID3D12GraphicsCommandList =
                device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None)?;
            list.Close()?;
            (allocator, list)
        };
        record(&list, &allocator, &root, &pipeline, commands)?;
        // SAFETY: a closed list on its own type's queue.
        unsafe { queue.ExecuteCommandLists(&[Some(list.cast()?)]) };
        held.push((allocator, list));
        Ok(())
    };
    let so_far = |what: String| {
        let now = memory(host);
        eprintln!(
            "sizing: allocators: {what}: private {:+.1} MB, the card's shared memory {:+.1} MB so far",
            (now.0 as f64 - start.0 as f64) / MB,
            (now.1 as f64 - start.1 as f64) / MB
        );
    };
    for i in 0..lists {
        if let Err(e) = one(&mut held, &line.queue) {
            so_far(format!("list {} of {lists} failed ({e})", i + 1));
            break;
        }
        if i % 64 == 63 {
            line.idle()?;
        }
        if i % 100 == 99 {
            so_far(format!("{} lists", i + 1));
        }
    }
    line.idle()?;
    let lists = held.len() as u64;
    if lists == 0 {
        return Ok(());
    }
    eprintln!("sizing: allocators: {lists} recorded and ran in {:.1} s", began.elapsed().as_secs_f64());
    let after = said("each allocator alive with its list, the list run", host, start, lists);
    for (allocator, _) in &held {
        // SAFETY: every list closed and run (the queue is idle).
        unsafe { allocator.Reset()? };
    }
    let after = said("then every allocator reset", host, after, lists);
    for (allocator, list) in &held {
        record(list, allocator, &root, &pipeline, 1)?;
    }
    let after = said("then every list recorded again with one pair", host, after, lists);
    drop(held);
    let after = said("then every allocator and list released", host, after, lists);
    let _ = after;
    // The same recordings through a ring: an allocator is reset once the
    // queue has passed its last list.
    let start = memory(host);
    let mut slots: Vec<(ID3D12CommandAllocator, ID3D12GraphicsCommandList, u64)> = Vec::with_capacity(ring as usize);
    for _ in 0..ring {
        // SAFETY: plain object creation, the list closed at once.
        unsafe {
            let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)?;
            let list: ID3D12GraphicsCommandList =
                device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None)?;
            list.Close()?;
            slots.push((allocator, list, 0));
        }
    }
    let mut most = start.0;
    let began = std::time::Instant::now();
    for i in 0..lists {
        let slot = &mut slots[(i % ring) as usize];
        line.wait(slot.2)?;
        // SAFETY: the queue has passed this allocator's last list.
        unsafe { slot.0.Reset()? };
        record(&slot.1, &slot.0, &root, &pipeline, commands)?;
        // SAFETY: a closed list on its own type's queue.
        unsafe { line.queue.ExecuteCommandLists(&[Some(slot.1.cast()?)]) };
        slot.2 = line.signal()?;
        most = most.max(memory(host).0);
    }
    line.idle()?;
    eprintln!("sizing: allocators: the ring recorded and ran the same in {:.1} s", began.elapsed().as_secs_f64());
    eprintln!(
        "sizing: the ring of {ring}: private {:+.1} MB at most while recording, the same work",
        (most as f64 - start.0 as f64) / MB
    );
    said("the ring at the end, all run", host, start, ring);
    Ok(())
}

/// Option 2. A reserved buffer as large as the title's GPU address range
/// needs, 64 KiB tiles mapped into it from heaps of ours scattered as title
/// pages are, and one heap tile mapped at two places.
///
/// `VICTORY_SIZING_IMAGE_GB` (64) for the buffer, halved until the device
/// takes it; `VICTORY_SIZING_TILES` (2000) tiles a round, about what a
/// frame's new pages would be, over `VICTORY_SIZING_ROUNDS` (20) rounds.
/// `VICTORY_SIZING_TILES_L0=1` also tries tiles from a heap in the PC's
/// memory (pool L0), which may remove the device: it is last, and off
/// unless asked.
#[test]
#[ignore = "a measurement on the card: run it by name with --ignored --nocapture"]
fn a_flat_tiled_image_of_title_memory() {
    let Some(host) = host() else {
        eprintln!("no host GPU");
        return;
    };
    if let Err(e) = tiled_image(host) {
        eprintln!("sizing: the tiled image failed: {e}");
    }
}

fn buffer_desc(width: u64) -> D3D12_RESOURCE_DESC {
    D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: width,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        ..Default::default()
    }
}

/// Maps each of `at` (tiles of `image`) to the heap tile beside it in
/// `heap`, or unmaps them (`heap` none), in one call with a region a tile.
fn map_tiles(queue: &ID3D12CommandQueue, image: &ID3D12Resource, at: &[(u32, u32)], heap: Option<&ID3D12Heap>) {
    let starts: Vec<D3D12_TILED_RESOURCE_COORDINATE> =
        at.iter().map(|&(tile, _)| D3D12_TILED_RESOURCE_COORDINATE { X: tile, ..Default::default() }).collect();
    let sizes = vec![D3D12_TILE_REGION_SIZE { NumTiles: 1, UseBox: false.into(), ..Default::default() }; at.len()];
    let flags = vec![if heap.is_some() { D3D12_TILE_RANGE_FLAG_NONE } else { D3D12_TILE_RANGE_FLAG_NULL }; at.len()];
    let offsets: Vec<u32> = at.iter().map(|&(_, of)| of).collect();
    let counts = vec![1u32; at.len()];
    // SAFETY: a live reserved buffer and heap; `at.len()` regions of one
    // tile each and as many ranges of one tile, in arrays that live through
    // the call.
    unsafe {
        queue.UpdateTileMappings(
            image,
            at.len() as u32,
            Some(starts.as_ptr()),
            Some(sizes.as_ptr()),
            heap,
            at.len() as u32,
            Some(flags.as_ptr()),
            Some(offsets.as_ptr()),
            Some(counts.as_ptr()),
            D3D12_TILE_MAPPING_FLAG_NONE,
        );
    }
}

fn tiled_image(host: &Host) -> windows::core::Result<()> {
    let device = &host.device;
    let mut options = D3D12_FEATURE_DATA_D3D12_OPTIONS::default();
    let mut address = D3D12_FEATURE_DATA_GPU_VIRTUAL_ADDRESS_SUPPORT::default();
    // SAFETY: plain queries into structures of their own sizes.
    unsafe {
        device.CheckFeatureSupport(D3D12_FEATURE_D3D12_OPTIONS, (&raw mut options).cast(), size_of_val(&options) as u32)?;
        let _ = device.CheckFeatureSupport(
            D3D12_FEATURE_GPU_VIRTUAL_ADDRESS_SUPPORT,
            (&raw mut address).cast(),
            size_of_val(&address) as u32,
        );
    }
    eprintln!(
        "sizing: tiled resources tier {}, {} address bits a resource, {} a process",
        options.TiledResourcesTier.0, address.MaxGPUVirtualAddressBitsPerResource, address.MaxGPUVirtualAddressBitsPerProcess
    );
    let start = memory(host);
    let mut gb = knob("VICTORY_SIZING_IMAGE_GB", 64).max(1);
    let image = loop {
        let mut made: Option<ID3D12Resource> = None;
        let began = std::time::Instant::now();
        // SAFETY: a plain reserved buffer of `gb` GB, no memory of its own.
        let result = unsafe {
            device.CreateReservedResource(
                &D3D12_RESOURCE_DESC {
                    Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
                    ..buffer_desc(gb << 30)
                },
                D3D12_RESOURCE_STATE_COMMON,
                None,
                &mut made,
            )
        };
        match (result, made) {
            (Ok(()), Some(image)) => {
                eprintln!("sizing: a reserved buffer of {gb} GB made in {:.2} ms", began.elapsed().as_secs_f64() * 1e3);
                break image;
            }
            (result, _) if gb > 1 => {
                eprintln!("sizing: a reserved buffer of {gb} GB refused ({:?}); halving", result.err());
                gb /= 2;
            }
            (result, _) => return Err(result.err().unwrap_or_else(windows::core::Error::empty)),
        }
    };
    let after = said("the reserved buffer, no tiles", host, start, 0);
    let tiles = knob("VICTORY_SIZING_TILES", 2000).clamp(1, 1 << 16) as u32;
    let rounds = knob("VICTORY_SIZING_ROUNDS", 20).max(1);
    let all = ((gb << 30) / TILE) as u32;
    // A heap of the card's memory for the round's tiles, and one more.
    let heap_tiles = tiles + 1;
    let mut heap: Option<ID3D12Heap> = None;
    // SAFETY: plain creation.
    unsafe {
        device.CreateHeap(
            &D3D12_HEAP_DESC {
                SizeInBytes: u64::from(heap_tiles) * TILE,
                Properties: D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() },
                Alignment: 0,
                Flags: D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS,
            },
            &mut heap,
        )?;
    }
    let heap = heap.ok_or_else(windows::core::Error::empty)?;
    let mut line = Line::new(device, D3D12_COMMAND_LIST_TYPE_DIRECT)?;
    // Scattered as title pages are: a stride that is no power of two, and a
    // start that moves each round, over the whole buffer.
    let stride = (all / tiles.max(1)).max(1) | 1;
    let mut calls = Vec::with_capacity(rounds as usize);
    let mut waits = Vec::with_capacity(rounds as usize);
    let mut unmaps = Vec::with_capacity(rounds as usize);
    for round in 0..rounds as u32 {
        let at: Vec<(u32, u32)> =
            (0..tiles).map(|i| ((round * 7919 + i * stride) % all, i)).collect();
        let began = std::time::Instant::now();
        map_tiles(&line.queue, &image, &at, Some(&heap));
        calls.push(began.elapsed().as_secs_f64());
        line.idle()?;
        waits.push(began.elapsed().as_secs_f64());
        if round + 1 < rounds as u32 {
            let began = std::time::Instant::now();
            map_tiles(&line.queue, &image, &at, None);
            line.idle()?;
            unmaps.push(began.elapsed().as_secs_f64());
        }
    }
    let median = |v: &mut Vec<f64>| {
        v.sort_by(f64::total_cmp);
        v.get(v.len() / 2).copied().unwrap_or(0.0) * 1e3
    };
    eprintln!(
        "sizing: {tiles} scattered tiles mapped in one call: the call {:.2} ms, to the queue having done it {:.2} ms, \
         unmapping them again {:.2} ms (medians of {rounds} rounds)",
        median(&mut calls),
        median(&mut waits),
        median(&mut unmaps)
    );
    let after = said(&format!("{tiles} scattered tiles mapped (their {} MB of card memory included)", (u64::from(heap_tiles) * TILE) >> 20), host, after, 0);
    // Run W's first try: +170 MB private for 2,000 scattered tiles, some
    // 85 KB a tile, which at a title's gigabytes would be gigabytes. Whether
    // that is the scatter (a page table of the card's for each lonely tile)
    // or the mapping itself: unmap them, then map as many in one run.
    let last = rounds as u32 - 1;
    let scattered: Vec<(u32, u32)> = (0..tiles).map(|i| ((last * 7919 + i * stride) % all, i)).collect();
    map_tiles(&line.queue, &image, &scattered, None);
    line.idle()?;
    let after = said("the scattered tiles unmapped again", host, after, 0);
    let run_at = all / 2;
    let began = std::time::Instant::now();
    // SAFETY: a live reserved buffer and heap; one region of `tiles` tiles
    // from `run_at` on, one range of as many from the heap's first tile, in
    // arrays that live through the call.
    unsafe {
        let at = D3D12_TILED_RESOURCE_COORDINATE { X: run_at, ..Default::default() };
        let size = D3D12_TILE_REGION_SIZE { NumTiles: tiles, UseBox: false.into(), ..Default::default() };
        let flags = [D3D12_TILE_RANGE_FLAG_NONE];
        let starts = [0u32];
        let counts = [tiles];
        line.queue.UpdateTileMappings(
            &image,
            1,
            Some(&raw const at),
            Some(&raw const size),
            &heap,
            1,
            Some(flags.as_ptr()),
            Some(starts.as_ptr()),
            Some(counts.as_ptr()),
            D3D12_TILE_MAPPING_FLAG_NONE,
        );
    }
    let call = began.elapsed().as_secs_f64() * 1e3;
    line.idle()?;
    eprintln!(
        "sizing: {tiles} tiles mapped as one run: the call {call:.2} ms, to the queue having done it {:.2} ms",
        began.elapsed().as_secs_f64() * 1e3
    );
    let after = said(&format!("{tiles} tiles mapped as one run"), host, after, 0);
    let _ = after;
    aliased(host, &mut line, &image, &heap, all, heap_tiles - 1)?;
    if knob("VICTORY_SIZING_TILES_L0", 0) == 1 {
        system_memory_tiles(host, &mut line, &image)?;
    }
    Ok(())
}

/// One heap tile (`spare`) at two tiles of `image` far apart: bytes copied
/// in through the first are read out through the second.
fn aliased(
    host: &Host,
    line: &mut Line,
    image: &ID3D12Resource,
    heap: &ID3D12Heap,
    all: u32,
    spare: u32,
) -> windows::core::Result<()> {
    let device = &host.device;
    let (first, second) = (all / 3, all / 3 * 2 + 1);
    map_tiles(&line.queue, image, &[(first, spare), (second, spare)], Some(heap));
    let (upload, data) = host.upload_buffer_own(TILE).ok_or_else(windows::core::Error::empty)?;
    let pattern: Vec<u8> = (0..TILE as usize).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect();
    // SAFETY: the upload buffer's own mapping of `TILE` bytes.
    unsafe { std::ptr::copy_nonoverlapping(pattern.as_ptr(), data, TILE as usize) };
    let mut back: Option<ID3D12Resource> = None;
    // SAFETY: plain creation, a readback buffer of a tile.
    unsafe {
        device.CreateCommittedResource(
            &D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_READBACK, ..Default::default() },
            D3D12_HEAP_FLAG_NONE,
            &buffer_desc(TILE),
            D3D12_RESOURCE_STATE_COPY_DEST,
            None,
            &mut back,
        )?;
    }
    let back = back.ok_or_else(windows::core::Error::empty)?;
    // SAFETY: plain creation; the list is recorded and closed here, and the
    // queue is waited for before the readback is mapped. Buffers in COMMON
    // are promoted by the copies and decay back after the list.
    unsafe {
        let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)?;
        let list: ID3D12GraphicsCommandList = device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None)?;
        list.CopyBufferRegion(image, u64::from(first) * TILE, &upload, 0, TILE);
        // The first copy promoted the buffer to COPY_DEST, and it is read
        // next, so it goes to COPY_SOURCE explicitly. Run W's first try had
        // a UAV barrier here, which leaves it a copy's destination, and read
        // nothing back: an invalid use, not an answer.
        list.ResourceBarrier(&[D3D12_RESOURCE_BARRIER {
            Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
            Anonymous: D3D12_RESOURCE_BARRIER_0 {
                Transition: std::mem::ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                    pResource: std::mem::transmute_copy(image),
                    Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                    StateBefore: D3D12_RESOURCE_STATE_COPY_DEST,
                    StateAfter: D3D12_RESOURCE_STATE_COPY_SOURCE,
                }),
            },
            ..Default::default()
        }]);
        list.CopyBufferRegion(&back, 0, image, u64::from(second) * TILE, TILE);
        list.Close()?;
        line.queue.ExecuteCommandLists(&[Some(list.cast()?)]);
        line.idle()?;
        let mut out = std::ptr::null_mut();
        back.Map(0, None, Some(&mut out))?;
        let same = std::slice::from_raw_parts(out.cast::<u8>(), TILE as usize) == pattern.as_slice();
        back.Unmap(0, None);
        eprintln!(
            "sizing: one heap tile at tiles {first} and {second}: what went in through the first {} through the second",
            if same { "reads back" } else { "does NOT read back" }
        );
    }
    Ok(())
}

/// Tiles from a heap in the PC's memory (custom, write-back, pool L0), as
/// an overflow for a full card would take them: whether the call is taken
/// and the device lives.
fn system_memory_tiles(host: &Host, line: &mut Line, image: &ID3D12Resource) -> windows::core::Result<()> {
    let device = &host.device;
    let mut heap: Option<ID3D12Heap> = None;
    // SAFETY: plain creation.
    let made = unsafe {
        device.CreateHeap(
            &D3D12_HEAP_DESC {
                SizeInBytes: 16 * TILE,
                Properties: D3D12_HEAP_PROPERTIES {
                    Type: D3D12_HEAP_TYPE_CUSTOM,
                    CPUPageProperty: D3D12_CPU_PAGE_PROPERTY_WRITE_BACK,
                    MemoryPoolPreference: D3D12_MEMORY_POOL_L0,
                    ..Default::default()
                },
                Alignment: 0,
                Flags: D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS,
            },
            &mut heap,
        )
    };
    let Some(heap) = heap.filter(|_| made.is_ok()) else {
        eprintln!("sizing: a heap of the PC's memory for tiles was refused: {:?}", made.err());
        return Ok(());
    };
    let at: Vec<(u32, u32)> = (0..16).map(|i| (100 + i, i)).collect();
    map_tiles(&line.queue, image, &at, Some(&heap));
    let lived = line.idle();
    // SAFETY: a plain query.
    let reason = unsafe { device.GetDeviceRemovedReason() };
    eprintln!(
        "sizing: tiles from the PC's memory: the queue {}, the device {}",
        if lived.is_ok() { "went on" } else { "stopped" },
        if reason.is_ok() { "is there".to_string() } else { format!("was removed ({reason:?})") }
    );
    Ok(())
}

/// Option 3. The private memory the driver keeps for compute pipelines, by
/// the size of their shader: `VICTORY_SIZING_PIPELINES` (500; run W's 2,000 took ten minutes) pipelines,
/// each its own shader of `VICTORY_SIZING_SHADER_OPS` (256) steps, compiled
/// first (the compiler's memory is not counted), then made, then half of
/// them released.
///
/// shortcut: compute only. The title's pipelines are mostly graphics, with
/// shaders of some 28 KB (`first bind ... size=27860` in run V); the line
/// says the bytes of these, so a figure a byte can be carried over.
#[test]
#[ignore = "a measurement on the card: run it by name with --ignored --nocapture"]
fn pipelines_cost_the_driver() {
    let Some(host) = host() else {
        eprintln!("no host GPU");
        return;
    };
    if let Err(e) = pipelines(host) {
        eprintln!("sizing: pipelines failed: {e}");
    }
}

/// A compute shader with `ops` steps of arithmetic of its own, `seed` making
/// it unlike every other.
fn shader(seed: u64, ops: u64) -> String {
    let mut body = String::new();
    for i in 0..ops {
        body.push_str(&format!(
            "    x = x * 0x{:x}u + (y ^ 0x{:x}u); y = (y >> {}) | (x << {}); a += asfloat(x & 0x3f7fffffu) * {}.5;\n",
            (seed.wrapping_mul(2_654_435_761).wrapping_add(i) as u32) | 1,
            (seed ^ (i << 8)) as u32,
            1 + i % 7,
            1 + (i + seed) % 5,
            i % 13
        ));
    }
    format!(
        r#"
#define RS "UAV(u0)"
RWByteAddressBuffer o : register(u0);
[RootSignature(RS)]
[numthreads(64, 1, 1)]
void main(uint3 id : SV_DispatchThreadID) {{
    uint x = o.Load(id.x * 4); uint y = x ^ {seed}u; float a = 0;
{body}    o.Store(id.x * 4, x ^ y ^ asuint(a));
}}
"#
    )
}

fn pipelines(host: &Host) -> windows::core::Result<()> {
    let count = knob("VICTORY_SIZING_PIPELINES", 500).max(2);
    let ops = knob("VICTORY_SIZING_SHADER_OPS", 256).max(1);
    let device = &host.device;
    let began = std::time::Instant::now();
    let mut codes = Vec::with_capacity(count as usize);
    for seed in 0..count {
        let source = shader(seed + 1, ops);
        codes.push(crate::hlsl::compile_for("a sizing shader", &source, "main", "cs_5_1")?);
    }
    let bytes: usize = codes.iter().map(Vec::len).sum();
    eprintln!(
        "sizing: pipelines: {count} shaders of {ops} steps compiled in {:.1} s, {:.1} KB of bytecode each",
        began.elapsed().as_secs_f64(),
        bytes as f64 / count as f64 / 1024.0
    );
    // SAFETY: the first shader's bytes hold the root signature all share.
    let root: ID3D12RootSignature = unsafe { device.CreateRootSignature(0, &codes[0])? };
    let start = memory(host);
    let began = std::time::Instant::now();
    let mut made = Vec::with_capacity(count as usize);
    for code in &codes {
        // SAFETY: plain creation from a shader of ours and a live root
        // signature.
        let pipeline: ID3D12PipelineState = unsafe {
            device.CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&root),
                CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
                ..Default::default()
            })?
        };
        made.push(pipeline);
    }
    eprintln!("sizing: pipelines: {count} made in {:.1} s", began.elapsed().as_secs_f64());
    let after = said("pipelines alive", host, start, count);
    let per_kb = (after.0 as f64 - start.0 as f64) / count as f64 / 1024.0;
    eprintln!(
        "sizing: pipelines: {:.1} KB of private memory a pipeline, {:.2} bytes for each byte of its shader",
        per_kb,
        per_kb * 1024.0 / (bytes as f64 / count as f64).max(1.0)
    );
    made.truncate((count / 2) as usize);
    said("then half of them released", host, after, count - count / 2);
    Ok(())
}
