"""Simulates the texture pool's placement policies (crates/victory-gpu/src/pool.rs).

Blocks of 64 MiB, sizes in 64 KiB units, pieces over half a block not pooled, as in the pool.
A synthetic stream of BC and RGBA textures with mip chains is made and let go, at random, in
groups that die together (an area unloaded) and alone, and the blocks held are compared with
the bytes alive. See docs/research/allocators.md for what it was run for and what it showed.

    python tools/pool-fit-sim.py            # every policy, every workload, four seeds
"""

import bisect
import math
import random
import sys

BLOCK = 1024  # 64 MiB in 64 KiB units


def texture_units(r):
    side = r.choice([128, 256, 256, 512, 512, 512, 1024, 1024, 1024, 2048, 2048, 4096])
    size = side * side * r.choice([0.5, 1, 1, 1, 4])  # BC1, BC7 (three times), RGBA8
    if r.random() < 0.7:
        size *= 4 / 3  # a full mip chain
    return max(1, -(-int(size) // 65536))


class Block:
    def __init__(self):
        self.free = [(0, BLOCK)]  # (start, length), sorted, never touching
        self.held = 0


def take(block, i, n):
    start, length = block.free[i]
    if length == n:
        block.free.pop(i)
    else:
        block.free[i] = (start + n, length - n)
    block.held += n
    return start


def give(block, start, n):
    f = block.free
    i = bisect.bisect(f, (start, 0))
    f.insert(i, (start, n))
    if i + 1 < len(f) and f[i][0] + f[i][1] == f[i + 1][0]:
        f[i] = (f[i][0], f[i][1] + f[i + 1][1])
        f.pop(i + 1)
    if i > 0 and f[i - 1][0] + f[i - 1][1] == f[i][0]:
        f[i - 1] = (f[i - 1][0], f[i - 1][1] + f[i][1])
        f.pop(i)
    block.held -= n


# Each policy is a key over (block, free range); the smallest key wins.
POLICIES = {
    # pool.rs today: the fullest block with room, the lowest place in it (first fit).
    "fullest-first-fit": lambda b, start, length, n: (-b.held, start),
    # Best fit over every block (what a TLSF or a size-ordered tree approximates).
    "best-fit": lambda b, start, length, n: (length, -b.held),
    # TLSF-like good fit: the smallest power-of-two class that fits, then the fullest block.
    "class-fit": lambda b, start, length, n: (int(math.log2(length)), -b.held, start),
    # An exact hole first, else as today.
    "exact-then-fullest": lambda b, start, length, n: (0 if length == n else 1, -b.held, start),
}


def place(blocks, n, key):
    best = None
    for b in blocks:
        if b is None:
            continue
        for i, (start, length) in enumerate(b.free):
            if length >= n:
                k = key(b, start, length, n)
                if best is None or k < best[0]:
                    best = (k, b, i)
    if best is None:
        b = Block()
        blocks.append(b)
        return b, take(b, 0, n)
    _, b, i = best
    return b, take(b, i, n)


def run(key, seed, group_sizes, steps, target=6000 * 1024 // 64):
    r = random.Random(seed)
    blocks, groups, alive, samples = [], [], 0, []
    for t in range(steps):
        if alive < target or r.random() < 0.5:
            group = []
            for _ in range(r.choice(group_sizes)):
                n = texture_units(r)
                if n > BLOCK // 2:
                    continue
                b, start = place(blocks, n, key)
                group.append((b, start, n))
                alive += n
            groups.append(group)
        else:
            j = r.randrange(len(groups))
            group = groups[j]
            groups[j] = groups[-1]
            groups.pop()
            for b, start, n in group:
                give(b, start, n)
                alive -= n
                if b.held == 0:
                    blocks[blocks.index(b)] = None
        if t > steps // 4 and t % 10 == 0:
            samples.append(sum(b is not None for b in blocks) * BLOCK / alive)
    return sum(samples) / len(samples)


WORKLOADS = {
    "alone": ([1], 40000),
    "mixed": ([1, 1, 1, 3, 10, 40], 3000),
    "groups-of-40": ([40], 3000),
}


def main():
    seeds = range(int(sys.argv[1]) if len(sys.argv) > 1 else 4)
    print("blocks held / bytes alive (1.00 = no waste), mean over seeds")
    for workload, (sizes, steps) in WORKLOADS.items():
        for name, key in POLICIES.items():
            v = [run(key, s, sizes, steps) for s in seeds]
            print(f"{workload:13} {name:19} {sum(v) / len(v):.3f}")


if __name__ == "__main__":
    main()
