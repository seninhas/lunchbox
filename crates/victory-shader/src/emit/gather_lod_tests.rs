//! Named-LOD gathers must use the named mip on an array as on a 2D image.
//! RDNA2 ISA 8.2.4, table 43: gather4_l takes x, y, slice, lod for a 2D
//! array; an offset word, when present, precedes those coordinates. Every
//! authored texel identifies its channel, layer, mip, row and column.

use super::host::{Dispatch, Host, Root, View};
use super::intersect_tests::build_compute_shader;
use super::HostShader;
use crate::native::{
    ComputeIo, HwStage, NativeProgram, ResourceType, RootParam, RootType, StageIo, UsedResource,
};

const SIZE: u32 = 32;
const MIPS: u16 = 6;
// Six layers must still be an array SRV, never the harness's cube view.
const LAYERS: u16 = 6;

struct Case {
    mip: u16,
    layer: f32,
    half_layer: u16,
    selected_layer: u16,
    offset: [i32; 2],
    channel: u8,
}

const CASES: [Case; 12] = [
    Case { mip: 0, layer: 0.0, half_layer: 0, selected_layer: 0, offset: [0, 0], channel: 0 },
    Case { mip: 1, layer: 1.0, half_layer: 0x3C00, selected_layer: 1, offset: [2, -1], channel: 1 },
    Case { mip: 2, layer: 2.0, half_layer: 0x4000, selected_layer: 2, offset: [-1, 1], channel: 2 },
    Case { mip: 3, layer: 0.0, half_layer: 0, selected_layer: 0, offset: [0, 0], channel: 3 },
    Case { mip: 1, layer: 0.5, half_layer: 0x3800, selected_layer: 0, offset: [-2, 3], channel: 0 },
    Case { mip: 2, layer: 1.5, half_layer: 0x3E00, selected_layer: 2, offset: [1, -1], channel: 1 },
    Case { mip: 1, layer: 2.5, half_layer: 0x4100, selected_layer: 2, offset: [7, -8], channel: 2 },
    Case { mip: 2, layer: -0.75, half_layer: 0xBA00, selected_layer: 0, offset: [0, 0], channel: 3 },
    Case { mip: 1, layer: 9.0, half_layer: 0x4880, selected_layer: 5, offset: [-1, 2], channel: 1 },
    Case { mip: 3, layer: 1.0, half_layer: 0x3C00, selected_layer: 1, offset: [-8, 7], channel: 0 },
    // Adjacent values around the half-layer boundary. The A16 inputs use
    // f16 neighbours, since both f32 neighbours become exactly 0.5 in f16.
    Case { mip: 2, layer: f32::from_bits(0x3EFF_FFFF), half_layer: 0x37FF, selected_layer: 0, offset: [1, -1], channel: 2 },
    Case { mip: 2, layer: f32::from_bits(0x3F00_0001), half_layer: 0x3801, selected_layer: 1, offset: [-1, 1], channel: 3 },
];

fn layer_word(case: &Case, a16: bool) -> u32 {
    if a16 {
        let lod = [0, 0x3C00, 0x4000, 0x4200][usize::from(case.mip)];
        u32::from(case.half_layer) | (lod << 16)
    } else {
        case.layer.to_bits()
    }
}

fn program(array: bool, offset: bool, a16: bool, nsa: bool, dynamic: bool) -> NativeProgram {
    assert!(!dynamic || array);
    let mut words = vec![
        0xBE81_0380, // s1 = 0: table address's upper half
        0xF40C_0400, 0xFA00_0000, // SRV to s[16:23]
        0xF408_0B00, 0xFA00_0020, // output UAV to s[44:47], clear of layer user data
        0x7E1E_0280, // v15 = 0: output byte offset
    ];
    // Point/clamp on all axes, full LOD range. Gather ignores the filter.
    for (k, word) in [0x92u32, 0x00FF_F000, 1 << 26, 0].into_iter().enumerate() {
        words.extend([0xBE98_03FF + ((k as u32) << 16), word]);
    }
    for (i, case) in CASES.iter().enumerate() {
        let mut addresses = Vec::new();
        if offset {
            let [x, y] = case.offset;
            addresses.push((x as u32 & 0x3F) | ((y as u32 & 0x3F) << 8));
        }
        if a16 {
            let lod = [0, 0x3C00, 0x4000, 0x4200][usize::from(case.mip)];
            addresses.push(0x3800_3800); // X/Y = 0.5, low half first
            addresses.push(if array {
                layer_word(case, true) // slice and LOD share a word
            } else {
                0xFFFF_0000 | lod // unused high half must not affect LOD
            });
        } else {
            addresses.extend([0.5f32.to_bits(), 0.5f32.to_bits()]);
            if array { addresses.push(case.layer.to_bits()); }
            addresses.push(f32::from(case.mip).to_bits());
        }
        let count = addresses.len();
        for (k, value) in addresses.into_iter().enumerate() {
            let reg = if nsa { 3 * k } else { k } as u32;
            let layer = usize::from(offset) + if a16 { 1 } else { 2 };
            if dynamic && k == layer {
                // A distinct runtime layer per case prevents literal folding.
                words.push(0x7E00_0200 | (reg << 17) | (i as u32 + 2));
            } else {
                words.extend([0x7E00_02FF | (reg << 17), value]);
            }
        }
        // image_gather4_l (0x44) / _l_o (0x54), one selected channel,
        // 2D or 2D_ARRAY, SRV s16, sampler s24, result v[10:13].
        let op = if offset { 0x54 } else { 0x44 };
        let dim = if array { 5 } else { 1 };
        words.extend([
            0xF000_0000 | (op << 18) | (dim << 3) | (1 << (8 + case.channel)) | (u32::from(nsa) << 1),
            0x00C4_0A00 | (u32::from(a16) << 30),
        ]);
        if nsa {
            let extra = (1..count).fold(0u32, |word, k| word | ((3 * k as u32) << (8 * (k - 1))));
            words.push(extra);
        }
        for channel in 0..4u32 {
            words.extend([
                0xE070_1000 | ((i as u32 * 4 + channel) * 4),
                0x800B_000F | ((10 + channel) << 8),
            ]);
        }
    }
    words.push(0xBF81_0000); // s_endpgm
    let mut layout = vec![RootParam {
        root: RootType::Table, table_offset_dwords: 0, sgprs: 1,
        base_register: 0, user_data: 0, slot: 0,
    }];
    if dynamic {
        layout.push(RootParam {
            root: RootType::Constants, table_offset_dwords: 0, sgprs: CASES.len() as u32,
            base_register: 0, user_data: 2, slot: 1,
        });
    }
    NativeProgram {
        stage: HwStage::Cs,
        wave64: false,
        vgprs: 16,
        layout,
        used: [(ResourceType::Srv, 0, 8), (ResourceType::Uav, 8, 4)]
            .map(|(kind, at, dwords)| UsedResource {
                kind, root: RootType::Table, table_offset_dwords: at,
                lower_bound: 0, stride: 0, dwords, user_data: 0, slot: 0,
            }).to_vec(),
        io: StageIo::Cs(ComputeIo { rsrc2: (if dynamic { 2 + CASES.len() as u32 } else { 2 }) << 1, threads: [1, 1, 1] }),
        code: words.into_iter().flat_map(u32::to_le_bytes).collect(),
    }
}

fn shader(array: bool, offset: bool, a16: bool, nsa: bool, dynamic: bool) -> HostShader {
    let native = program(array, offset, a16, nsa, dynamic);
    let decoded = crate::gfx10::decode(&native.code).expect("synthetic instructions decode");
    let name = if offset { "image_gather4_l_o" } else { "image_gather4_l" };
    let gathers: Vec<_> = decoded.iter().filter(|inst| inst.name() == Some(name)).collect();
    assert_eq!(gathers.len(), CASES.len());
    for inst in gathers {
        let crate::gfx10::Fields::Image { addr, dim, a16: packed, .. } = inst.fields(false) else {
            panic!("an image instruction");
        };
        let count = usize::from(offset) + if a16 { 2 } else { 3 + usize::from(array) };
        let regs: Vec<_> = addr.into_iter().flat_map(|operand| match operand {
            crate::gfx10::Operand::Vector { reg, dwords } => (reg..reg + u16::from(dwords)).collect::<Vec<_>>(),
            _ => panic!("an image address VGPR"),
        }).collect();
        let expected: Vec<u16> = (0..count as u16).map(|k| if nsa { 3 * k } else { k }).collect();
        assert_eq!(regs, expected);
        assert_eq!(packed, a16);
        assert_eq!(dim, if array { 5 } else { 1 });
        assert_eq!(inst.words.len(), if nsa { 3 } else { 2 });
    }
    let mut shader = build_compute_shader(&native).expect("named-LOD gather translates").0;
    shader.static_samplers = shader.samplers.iter().map(|&words| super::StaticSampler::from_words(words)).collect();
    assert_eq!(shader.static_samplers.len(), 1);
    assert_eq!(shader.static_samplers[0].filter, 0);
    assert_eq!(shader.static_samplers[0].address, [3; 3]);
    let runtime_layers = shader.user_data.iter()
        .filter(|u| u.root == RootType::Constants && u.slot == 1).count();
    assert_eq!(runtime_layers, if dynamic { CASES.len() } else { 0 });
    shader
}

fn texel(layer: u16, mip: u16, x: u32, y: u32, channel: u8) -> f32 {
    (u32::from(channel) * 1_000_000 + u32::from(layer) * 100_000
        + u32::from(mip) * 10_000 + y * 100 + x) as f32
}

fn check_reads(array: bool, warp: bool, dynamic: bool) {
    let _one = super::valu_tests::ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let name = if warp { "WARP" } else { "hardware" };
    let Ok(host) = Host::new(warp) else {
        eprintln!("no SM 6.6 {name} device; skipped");
        return;
    };
    // SAFETY: resolve this live device's LUID through its DXGI runtime.
    let desc = unsafe {
        use windows::Win32::Graphics::Dxgi::*;
        let factory: IDXGIFactory4 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).unwrap();
        let adapter: IDXGIAdapter1 = factory.EnumAdapterByLuid(host.device.GetAdapterLuid()).unwrap();
        adapter.GetDesc1().unwrap()
    };
    let end = desc.Description.iter().position(|&x| x == 0).unwrap_or(desc.Description.len());
    eprintln!("{name}: {}, vendor={:04x}, device={:04x}, flags={:#x}",
        String::from_utf16_lossy(&desc.Description[..end]), desc.VendorId, desc.DeviceId, desc.Flags);
    let layers = if array { LAYERS } else { 1 };
    let texels: Vec<_> = (0..layers).flat_map(|layer| (0..MIPS).flat_map(move |mip| {
        let size = SIZE >> mip;
        (0..size * size).map(move |i| std::array::from_fn(|channel| texel(layer, mip, i % size, i / size, channel as u8)))
    })).collect();
    for offset in [false, true] {
        for a16 in [false, true] {
            for nsa in [false, true] {
                let shader = shader(array, offset, a16, nsa, dynamic);
                let (root, pso) = host.compute_pipeline(&shader).unwrap();
                let mut user = vec![0; shader.user_data_dwords() as usize];
                for u in &shader.user_data {
                    user[u.index as usize] = match (u.root, u.slot) {
                        (RootType::Table, 0) => 0,
                        (RootType::Constants, 1) => layer_word(&CASES[u.dword as usize], a16),
                        other => panic!("unexpected user data {other:?}"),
                    };
                }
                let view = if array { View::TextureArray(SIZE, SIZE, layers, MIPS, &texels) }
                    else { View::TextureMips(SIZE, SIZE, MIPS, &texels) };
                let out = host.dispatch(&root, &pso, &Dispatch {
                    roots: vec![(0, Root::Constants(user))],
                    views: &[view, View::RawUav(4 * CASES.len() as u32)],
                    samplers: &[], groups: [1, 1, 1],
                }).unwrap();
                let got: Vec<f32> = out[0].iter().copied().map(f32::from_bits).collect();
                for (i, case) in CASES.iter().enumerate() {
                    let side = (SIZE >> case.mip) as i32;
                    let [x, y] = if offset { case.offset } else { [0, 0] };
                    let lo = side / 2 - 1;
                    let layer = if array { case.selected_layer } else { 0 };
                    // Gather order: (u0,v1), (u1,v1), (u1,v0), (u0,v0).
                    let expected = [(0, 1), (1, 1), (1, 0), (0, 0)].map(|(dx, dy)| {
                        texel(layer, case.mip, (lo + x + dx).clamp(0, side - 1) as u32,
                            (lo + y + dy).clamp(0, side - 1) as u32, case.channel)
                    });
                    assert_eq!(&got[i * 4..i * 4 + 4], &expected,
                        "{name}, array={array}, offset={offset}, a16={a16}, nsa={nsa}, dynamic={dynamic}, case={i}, mip={}, layer={}",
                        case.mip, case.layer);
                }
                eprintln!("{name}, array={array}, offset={offset}, a16={a16}, nsa={nsa}, dynamic={dynamic}: {} gathers matched", CASES.len());
            }
        }
    }
}

#[test]
fn named_lod_gathers_translate_and_validate() {
    for array in [false, true] {
        for offset in [false, true] {
            for a16 in [false, true] {
                for nsa in [false, true] {
                    for dynamic in [false, true] {
                        if !dynamic || array { shader(array, offset, a16, nsa, dynamic); }
                    }
                }
            }
        }
    }
}

#[test]
fn named_lod_array_gathers_read_mips_and_layers_on_warp() { check_reads(true, true, false); }

#[test]
fn named_lod_array_gathers_read_mips_and_layers_on_hardware() { check_reads(true, false, false); }

#[test]
fn named_lod_array_gathers_read_dynamic_layers_on_warp() { check_reads(true, true, true); }

#[test]
fn named_lod_array_gathers_read_dynamic_layers_on_hardware() { check_reads(true, false, true); }

#[test]
fn named_lod_2d_gathers_keep_their_mips_on_warp() { check_reads(false, true, false); }

#[test]
fn named_lod_2d_gathers_keep_their_mips_on_hardware() { check_reads(false, false, false); }
