//! What the layer's own D3D12 buffers, textures and heaps hold while they
//! live, by the code that made them and by kind of memory (diagnostics).
//!
//! Run V's memory map had 13.0 GB of write-combined memory at host addresses
//! in blocks of 32 and 64 MB and 9.0 GB of private bytes no counter named,
//! while the layer counted what it had *made* (upload buffers 8.4 GB, shared
//! buffers 11.6 GB, card buffers 58.5 GB since the start) and not what was
//! still alive. Here each object of ours is noted when it is made, with the
//! place in the code that asked for it and its kind of memory, and taken off
//! when D3D12 lets it go (a private-data object of ours is released with
//! it). A line every ten seconds gives the totals by kind and the places
//! that hold the most.
//!
//! On in diagnostics builds (`VICTORY_ALIVE_BYTES=0` turns it off), and in
//! release builds with `VICTORY_ALIVE_BYTES=1`. Pieces cut from blocks of
//! ours (`crate::pool`) are not counted again: the block is.

use std::collections::HashMap;
use std::ffi::c_void;
use std::panic::Location;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::{GUID, HRESULT, IUnknown, Interface};

/// Whether objects are counted.
pub(crate) fn on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| match std::env::var_os("VICTORY_ALIVE_BYTES") {
        Some(v) => v == "1",
        None => cfg!(feature = "diagnostics") && !cfg!(test),
    })
}

/// The kind of memory an object of ours takes.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Kind {
    /// `D3D12_HEAP_TYPE_UPLOAD`: the PC's memory, write-combined.
    Upload,
    /// `D3D12_HEAP_TYPE_READBACK`: the PC's memory, cached.
    Readback,
    /// The card's own memory (`DEFAULT`, or custom in L1).
    Card,
    /// Custom heap in the PC's memory (L0), write-combined.
    SharedCombined,
    /// Custom heap in the PC's memory (L0), write-back (cached).
    SharedCached,
    /// `D3D12_HEAP_TYPE_GPU_UPLOAD`: the card's memory the CPU maps.
    CardMapped,
    Other,
}

impl Kind {
    pub(crate) fn of(properties: &D3D12_HEAP_PROPERTIES) -> Self {
        match properties.Type {
            D3D12_HEAP_TYPE_UPLOAD => Self::Upload,
            D3D12_HEAP_TYPE_READBACK => Self::Readback,
            D3D12_HEAP_TYPE_DEFAULT => Self::Card,
            D3D12_HEAP_TYPE_GPU_UPLOAD => Self::CardMapped,
            D3D12_HEAP_TYPE_CUSTOM if properties.MemoryPoolPreference == D3D12_MEMORY_POOL_L1 => Self::Card,
            D3D12_HEAP_TYPE_CUSTOM if properties.CPUPageProperty == D3D12_CPU_PAGE_PROPERTY_WRITE_BACK => Self::SharedCached,
            D3D12_HEAP_TYPE_CUSTOM => Self::SharedCombined,
            _ => Self::Other,
        }
    }

    const ALL: [Kind; 7] =
        [Self::Upload, Self::SharedCombined, Self::SharedCached, Self::Readback, Self::Card, Self::CardMapped, Self::Other];

    fn index(self) -> usize {
        Self::ALL.iter().position(|&k| k == self).unwrap_or(6)
    }

    fn name(self) -> &'static str {
        match self {
            Self::Upload => "upload (PC, write-combined)",
            Self::SharedCombined => "shared L0 write-combined",
            Self::SharedCached => "shared L0 write-back",
            Self::Readback => "readback (PC)",
            Self::Card => "card",
            Self::CardMapped => "card mapped by the CPU",
            Self::Other => "other",
        }
    }
}

/// Objects and bytes alive by kind.
static BY_KIND: [[AtomicU64; 2]; 7] = [const { [AtomicU64::new(0), AtomicU64::new(0)] }; 7];

/// Where in the code, and which kind: objects and bytes alive, and made in all.
type Place = (&'static str, u32, Kind);
static BY_PLACE: Mutex<Option<HashMap<Place, [u64; 3]>>> = Mutex::new(None);

fn add(place: Place, bytes: u64, sign: i64) {
    let [count, total] = &BY_KIND[place.2.index()];
    if sign > 0 {
        count.fetch_add(1, Ordering::Relaxed);
        total.fetch_add(bytes, Ordering::Relaxed);
    } else {
        count.fetch_sub(1, Ordering::Relaxed);
        total.fetch_sub(bytes, Ordering::Relaxed);
    }
    let mut map = BY_PLACE.lock().unwrap_or_else(|e| e.into_inner());
    let row = map.get_or_insert_with(HashMap::new).entry(place).or_default();
    if sign > 0 {
        row[0] += 1;
        row[1] += bytes;
        row[2] += 1;
    } else {
        row[0] = row[0].saturating_sub(1);
        row[1] = row[1].saturating_sub(bytes);
    }
}

/// A committed resource of ours was made by the code at `at`: counted until
/// it goes.
pub(crate) fn resource(resource: &ID3D12Resource, at: &'static Location<'static>) {
    if !on() {
        return;
    }
    let mut properties = D3D12_HEAP_PROPERTIES::default();
    // SAFETY: a live committed resource; a placed or reserved one fails and
    // is left out (its heap is counted, or it has none).
    if unsafe { resource.GetHeapProperties(Some(&mut properties), None) }.is_err() {
        return;
    }
    // SAFETY: as above.
    let desc = unsafe { resource.GetDesc() };
    let bytes = if desc.Dimension == D3D12_RESOURCE_DIMENSION_BUFFER {
        desc.Width
    } else {
        let mut device: Option<ID3D12Device> = None;
        // SAFETY: a live resource; the out pointer is ours.
        if unsafe { resource.GetDevice(&mut device) }.is_err() {
            return;
        }
        let Some(device) = device else { return };
        // SAFETY: a description of a live resource.
        unsafe { device.GetResourceAllocationInfo(0, &[desc]) }.SizeInBytes
    };
    let Ok(object) = resource.cast::<ID3D12Object>() else { return };
    watch(&object, (at.file(), at.line(), Kind::of(&properties)), bytes);
}

/// A heap of ours was made by the code at `at`.
pub(crate) fn heap(heap: &ID3D12Heap, at: &'static Location<'static>) {
    if !on() {
        return;
    }
    // SAFETY: a live heap.
    let desc = unsafe { heap.GetDesc() };
    let Ok(object) = heap.cast::<ID3D12Object>() else { return };
    watch(&object, (at.file(), at.line(), Kind::of(&desc.Properties)), desc.SizeInBytes);
}

#[repr(C)]
struct Notice {
    methods: &'static [*const (); 3],
    references: AtomicU32,
    place: Place,
    bytes: u64,
}

struct Methods([*const (); 3]);
// SAFETY: function addresses only.
unsafe impl Sync for Methods {}
static NOTICE: Methods = Methods([query as *const (), add_ref as *const (), release as *const ()]);

unsafe extern "system" fn query(this: *mut c_void, iid: *const GUID, out: *mut *mut c_void) -> HRESULT {
    // SAFETY: COM's arguments.
    unsafe {
        if out.is_null() {
            return HRESULT(0x8000_4003_u32 as i32);
        }
        if iid.as_ref().is_some_and(|iid| *iid == IUnknown::IID) {
            add_ref(this);
            *out = this;
            return HRESULT(0);
        }
        *out = std::ptr::null_mut();
    }
    HRESULT(0x8000_4002_u32 as i32)
}

unsafe extern "system" fn add_ref(this: *mut c_void) -> u32 {
    // SAFETY: one of ours, alive while a reference to it is.
    unsafe { (*this.cast::<Notice>()).references.fetch_add(1, Ordering::Relaxed) + 1 }
}

unsafe extern "system" fn release(this: *mut c_void) -> u32 {
    // SAFETY: as above; the last reference frees the box it was made as.
    unsafe {
        let left = (*this.cast::<Notice>()).references.fetch_sub(1, Ordering::AcqRel) - 1;
        if left == 0 {
            let gone = Box::from_raw(this.cast::<Notice>());
            add(gone.place, gone.bytes, -1);
        }
        left
    }
}

/// Counts `object` and has it told when it goes.
fn watch(object: &ID3D12Object, place: Place, bytes: u64) {
    const KEY: GUID = GUID::from_u128(0x6b1e0f42_3c8d_4a57_9e2b_d17a40c5e8f1);
    add(place, bytes, 1);
    let notice = Box::into_raw(Box::new(Notice { methods: &NOTICE.0, references: AtomicU32::new(1), place, bytes }));
    // SAFETY: a COM object of ours with one reference, which this drops; the
    // object takes its own and releases it when it goes.
    unsafe {
        let notice = IUnknown::from_raw(notice.cast());
        if object.SetPrivateDataInterface(&KEY, &notice).is_err() {
            // Not told when it goes: not counted.
            add(place, bytes, -1);
        }
    }
}

/// The line, every ten seconds: alive by kind, and the 25 places that hold
/// the most.
pub(crate) fn line() {
    if !on() {
        return;
    }
    static LAST: AtomicU64 = AtomicU64::new(0);
    let now = crate::host::now_ms();
    let last = LAST.load(Ordering::Relaxed);
    if now < last + 10_000 || LAST.compare_exchange(last, now, Ordering::Relaxed, Ordering::Relaxed).is_err() {
        return;
    }
    let mb = |b: u64| b as f64 / (1 << 20) as f64;
    let kinds: Vec<String> = Kind::ALL
        .iter()
        .map(|k| {
            let [count, bytes] = &BY_KIND[k.index()];
            format!("{} {} ({:.0} MB)", k.name(), count.load(Ordering::Relaxed), mb(bytes.load(Ordering::Relaxed)))
        })
        .collect();
    let mut rows: Vec<(Place, [u64; 3])> = BY_PLACE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map(|m| m.iter().map(|(p, r)| (*p, *r)).collect())
        .unwrap_or_default();
    rows.sort_by_key(|r| std::cmp::Reverse(r.1[1]));
    let places: Vec<String> = rows
        .iter()
        .take(25)
        .filter(|r| r.1[1] > 0)
        .map(|((file, line, kind), [count, bytes, made])| {
            let file = file.rsplit_once("src").map_or(*file, |(_, f)| f.trim_start_matches(['/', '\\']));
            format!("{file}:{line} {} {count} alive ({:.0} MB), {made} made", kind.name(), mb(*bytes))
        })
        .collect();
    tracing::info!(
        "our D3D12 memory alive (VICTORY_ALIVE_BYTES): {}; by where it was made: {}",
        kinds.join(", "),
        places.join("; ")
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_follow_the_heap_properties() {
        let custom = |pool, page| D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_CUSTOM,
            MemoryPoolPreference: pool,
            CPUPageProperty: page,
            ..Default::default()
        };
        assert_eq!(Kind::of(&D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_UPLOAD, ..Default::default() }), Kind::Upload);
        assert_eq!(Kind::of(&D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() }), Kind::Card);
        assert_eq!(Kind::of(&custom(D3D12_MEMORY_POOL_L0, D3D12_CPU_PAGE_PROPERTY_WRITE_BACK)), Kind::SharedCached);
        assert_eq!(Kind::of(&custom(D3D12_MEMORY_POOL_L0, D3D12_CPU_PAGE_PROPERTY_WRITE_COMBINE)), Kind::SharedCombined);
        assert_eq!(Kind::of(&custom(D3D12_MEMORY_POOL_L1, D3D12_CPU_PAGE_PROPERTY_NOT_AVAILABLE)), Kind::Card);
    }

    #[test]
    fn a_place_counts_up_and_down() {
        let place = ("test.rs", 1, Kind::Other);
        add(place, 100, 1);
        add(place, 50, 1);
        add(place, 100, -1);
        let row = BY_PLACE.lock().unwrap().as_ref().unwrap()[&place];
        assert_eq!(row, [1, 50, 2]);
    }
}
