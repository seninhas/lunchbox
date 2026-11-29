# Memory allocators: which algorithms fit this layer (2026-11-29)

The question: which allocation algorithms (D3D12MA-style sub-allocation, TLSF, buddy and slab
allocators, placed-resource aliasing, defragmentation) would lower what the layer commits and
what it holds in the card, on a 32 GB PC with a 16 GB card (RTX 5070 Ti) that ran out of
Windows commit: the game at 30 to 35 GB committed, about 5 GB of it host copies, the card at
15.6 of 16 GB.

## What is already there

| Memory | Allocator | Algorithm |
|---|---|---|
| Textures the title fills, and their staging (`pool.rs`) | 64 MiB heaps, placed resources | Free ranges per block in a `BTreeMap`; address-ordered first fit in the fullest block with room (`VICTORY_POOL_FULLEST`); pieces rest 2.5 s before reuse; empty blocks kept by budget, 2 when commit is short |
| Small textures (`SMALL`) | 64 MiB heaps of their own | The same, at 4 KiB placement |
| CPU buffers up to 4 MiB (`cpu_buffer`) | 64 MiB heaps, upload and shared kinds | The same, 64 KiB pieces |
| Indirect budgets (`VICTORY_BUDGET_PACK`) | 64 KiB buffers | A slab of 256-byte slots |
| Upload arenas (`upload.rs`) | Reservations committed piecewise | Bump allocation, reset per list |
| Windows over title memory (`shadow.rs`) | One host buffer per window | A fixed grid: 4 MiB cells, or 1 MiB and tails |
| Command allocators | The driver's | Pooled; trimmed with `VICTORY_ALLOCATOR_TRIM` |

So the D3D12MA ideas are in place already: large heaps cut into placed resources, slabs for the
smallest objects, budget-driven retention of empty blocks. Per the comment at `pool.rs` on
`spare_kept`, the card's memory is counted against the PC's commit too, so bytes held in the
card are commit charge as much as bytes in RAM.

## The texture pool's placement, simulated

`tools/pool-fit-sim.py` replays the pool's rules (64 MiB blocks, 64 KiB units, pieces over half
a block not pooled) with a synthetic stream of BC and RGBA textures and mip chains, and compares
four placement policies: today's, best fit over every block (what TLSF or a size-ordered tree
gives), a TLSF-like power-of-two class fit, and an exact hole first. It reports blocks held over
bytes alive; 1.00 is no waste.

Three seeds each (`python tools/pool-fit-sim.py 3`):

| Workload | Today's (fullest block, first fit) | Best fit | Power-of-two class fit | Exact hole first |
|---|---|---|---|---|
| Textures let go one at a time | 1.200 | 1.101 | 1.124 | 1.120 |
| Mixed: alone and in groups of 3 to 40 | 1.137 | 1.134 | 1.134 | 1.133 |
| Groups of 40 that go together | 1.140 | 1.130 | 1.130 | 1.130 |

What it says:

- Where textures go one at a time, best fit holds about 8 % fewer blocks than today's policy:
  half the waste.
- Where they go in groups (an area unloaded), or a mix, every policy is within one percent. An
  earlier run of groups of exactly 40 had best fit slightly worse, so the sign there is noise.
- A buddy allocator was not simulated: it rounds every piece up to a power of two, and a texture
  with its mip chain is 4/3 of one.

The pool's placement is therefore close to as good as the alternatives, and the gain from best
fit depends on how the title lets textures go, which only a run says. Best fit is added behind
`VICTORY_POOL_FIT=best` (off by default) so a run can tell: compare the `VICTORY_POOL_STATS=1`
lines (blocks, free bytes, how full) with it and without it over the same stretch. On 9 GB of
pooled textures, 8 % would be about 0.7 GB of the card and of commit.

What would reclaim the 12 to 20 % the simulation shows held in holes is defragmentation, as
DXVK 2.5 does: move live textures out of sparse blocks and free the block. Here a texture is
named by descriptors in the title's heaps and by lists in flight, so a move means rewriting every
descriptor that names it and waiting for the lists. Not attempted; worth it only if a run's pool
census (`VICTORY_POOL_STATS`) shows the holes at gigabytes.

## Windows over title memory: a coarser grid than needed

Memory a draw reads outside any title buffer is copied into a window, a host buffer of its
4 MiB cell, all of it the PC's memory whatever is read: 803 windows held 3.3 GB in run 60 where
everything ever asked for lay within 1.6 GB. Cut on a 1 MiB grid, with asks without a length
taking only their cell's tail (`VICTORY_WINDOW_KB=1024`, `VICTORY_WINDOW_TAILS=1`), an RTX 5060
Laptop PC with 16 GB of RAM measured windows 3,400 -> 2,598 MB, the card's share of the PC's
memory 6.0 -> 5.2 GB, and the slowest tenth of seconds 3.7 -> 11.9 fps.

`scripts/play-foxhound.ps1` set both on PCs of 16 GB only, and `victory play` (and so
`Play-MyRig.cmd`) set neither. With this change both are the default on PCs of 32 GiB of RAM or
less (`residency::limited_host_ram`); a setting still decides, and larger PCs keep 4 MiB.

## The rest, and why not now

| Algorithm | Where it would go | Verdict |
|---|---|---|
| Buddy allocator | Texture or buffer blocks | Rounds every piece up to a power of two: textures with mip chains are 4/3 of one, so a third of each would be lost. Worse than today |
| Slab for small title buffers | Card copies under 64 KiB (each is a placed buffer at 64 KiB) | Could pay if many copies are small. `VICTORY_DUP_CENSUS=1` logs how many copies are under 64 KiB and the bytes they hold; decide from one run's line. A shared buffer means shared barriers, as `budget_pack` explains |
| Aliasing placed resources | Render targets of passes that do not overlap | The title owns its targets and their lifetimes; aliasing them needs to know which passes never overlap, which only the title knows |
| TLSF | Texture and buffer blocks | Its placement is best fit's to within a size class (simulated above). Its other gain, O(1) allocation, is not needed: the pool's cost is the driver's heap creation, not the search |
| Defragmentation | Texture pool | Above |

## Sources

- `crates/victory-gpu/src/pool.rs`, `shadow.rs` (`window`, `tails`), `residency.rs`, `upload.rs`
- `docs/unified-memory-audit.md`, section 6
- DXVK 2.5 release (memory allocator rewrite, defragmentation):
  https://linuxiac.com/dxvk-2-5-released/
- Johnstone and Wilson, "The memory fragmentation problem: solved?" (ISMM 1998): address-ordered
  first fit and best fit fragment about equally on real programs, which the simulation repeats.
