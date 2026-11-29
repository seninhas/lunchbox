//! Explicit-LOD samples with signed texel offsets: the offset precedes the
//! coordinates and the LOD follows them, including with A16 and NSA addresses.
//! Each synthetic mip stores its level and texel coordinates so a wrong LOD,
//! offset sign or offset scale changes the result independently.

use super::host::{Dispatch, Host, Root, View};
use super::intersect_tests::build_compute_shader;
use super::HostShader;
use crate::native::{
    ComputeIo, HwStage, NativeProgram, ResourceType, RootParam, RootType, StageIo, UsedResource,
};

const SIZE: u32 = 32;
const MIPS: u16 = 6;
const CASES: [(u32, [i32; 2]); 8] = [
    (0, [0, 0]),
    (1, [0, 0]),
    (2, [0, 0]),
    (3, [0, 0]),
    (1, [2, -3]),
    (2, [-2, 1]),
    (0, [7, -8]),
    (3, [-1, 1]),
];

fn program(a16: bool, nsa: bool) -> NativeProgram {
    let mut words = vec![
        0xBE81_0380, // s_mov_b32 s1, 0: table address's upper half
        0xF40C_0400,
        0xFA00_0000, // s_load_dwordx8 s[16:23], s[0:1], 0: SRV
        0xF408_0300,
        0xFA00_0020, // s_load_dwordx4 s[12:15], s[0:1], 32: output UAV
        0x7E1E_0280, // v_mov_b32 v15, 0: output byte offset
    ];
    // Point filtering, including the mip, clamp on all axes, full LOD range.
    for (k, word) in [0x92u32, 0x00FF_F000, 1 << 26, 0].into_iter().enumerate() {
        words.extend([0xBE98_03FF + ((k as u32) << 16), word]);
    }
    for (i, &(lod, [x, y])) in CASES.iter().enumerate() {
        let offset = (x as u32 & 0x3F) | ((y as u32 & 0x3F) << 8);
        let addresses = if a16 {
            let half_lod = [0, 0x3C00, 0x4000, 0x4200][lod as usize];
            // The offset is a whole word. X/Y share a word; LOD is the
            // following low half, with a deliberately invalid unused high half.
            vec![offset, 0x3800_3800, 0xFFFF_0000 | half_lod]
        } else {
            vec![offset, 0.5f32.to_bits(), 0.5f32.to_bits(), (lod as f32).to_bits()]
        };
        for (k, value) in addresses.into_iter().enumerate() {
            let reg = if nsa { 3 * k } else { k } as u32;
            words.extend([0x7E00_02FF | (reg << 17), value]);
        }
        // image_sample_l_o (0x34), 2D, XYZW, SRV s16, sampler s24,
        // result v10-v13. NSA deliberately uses non-consecutive VGPRs.
        words.extend([
            0xF000_0F08 | (0x34 << 18) | (u32::from(nsa) << 1),
            0x00C4_0A00 | (u32::from(a16) << 30),
        ]);
        if nsa {
            words.push(0x0009_0603);
        }
        for channel in 0..4u32 {
            words.extend([
                0xE070_1000 | ((i as u32 * 4 + channel) * 4),
                0x8003_000F | ((10 + channel) << 8),
            ]);
        }
    }
    words.push(0xBF81_0000); // s_endpgm
    NativeProgram {
        stage: HwStage::Cs,
        wave64: false,
        vgprs: 16,
        layout: vec![RootParam {
            root: RootType::Table,
            table_offset_dwords: 0,
            sgprs: 1,
            base_register: 0,
            user_data: 0,
            slot: 0,
        }],
        used: [(ResourceType::Srv, 0, 8), (ResourceType::Uav, 8, 4)]
            .map(|(kind, at, dwords)| UsedResource {
                kind,
                root: RootType::Table,
                table_offset_dwords: at,
                lower_bound: 0,
                stride: 0,
                dwords,
                user_data: 0,
                slot: 0,
            })
            .to_vec(),
        io: StageIo::Cs(ComputeIo { rsrc2: 2 << 1, threads: [1, 1, 1] }),
        code: words.into_iter().flat_map(u32::to_le_bytes).collect(),
    }
}

fn shader(a16: bool, nsa: bool) -> HostShader {
    let native = program(a16, nsa);
    let decoded = crate::gfx10::decode(&native.code).expect("synthetic instructions decode");
    let samples: Vec<_> = decoded.iter().filter(|inst| inst.name() == Some("image_sample_l_o")).collect();
    assert_eq!(samples.len(), CASES.len());
    for inst in samples {
        let crate::gfx10::Fields::Image { addr, a16: packed, .. } = inst.fields(false) else {
            panic!("an image instruction");
        };
        let regs: Vec<_> = addr.into_iter().flat_map(|operand| match operand {
            crate::gfx10::Operand::Vector { reg, dwords } => (reg..reg + u16::from(dwords)).collect::<Vec<_>>(),
            _ => panic!("an image address VGPR"),
        }).collect();
        let expected: Vec<u16> = (0..if a16 { 3 } else { 4 }).map(|k| if nsa { 3 * k } else { k }).collect();
        assert_eq!(packed, a16);
        assert_eq!(regs, expected);
        assert_eq!(inst.words.len(), if nsa { 3 } else { 2 });
    }
    let mut shader = build_compute_shader(&native).expect("explicit LOD with offsets translates").0;
    shader.static_samplers = shader.samplers.iter().map(|&words| super::StaticSampler::from_words(words)).collect();
    assert_eq!(shader.static_samplers.len(), 1);
    assert_eq!(shader.static_samplers[0].filter, 0);
    assert_eq!(shader.static_samplers[0].address, [3; 3]);
    assert!(shader.static_samplers[0].max_lod > f32::from(MIPS));
    shader
}

#[test]
fn explicit_lod_offset_samples_translate_and_validate() {
    for a16 in [false, true] {
        for nsa in [false, true] {
            shader(a16, nsa);
        }
    }
}

#[test]
fn explicit_lod_offset_samples_read_the_named_mip_and_texel() {
    let _one = super::valu_tests::ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let texels: Vec<[f32; 4]> = (0..MIPS).flat_map(|mip| {
        let side = SIZE >> mip;
        (0..side * side).map(move |i| [f32::from(mip), (i % side) as f32, (i / side) as f32, 1.0])
    }).collect();
    for (name, warp) in [("WARP", true), ("hardware", false)] {
        let Ok(host) = Host::new(warp) else {
            eprintln!("no SM 6.6 {name} device; skipped");
            continue;
        };
        for a16 in [false, true] {
            for nsa in [false, true] {
                let shader = shader(a16, nsa);
                let (root, pso) = host.compute_pipeline(&shader).unwrap();
                let out = host.dispatch(&root, &pso, &Dispatch {
                    roots: vec![(0, Root::Constants(vec![0; shader.user_data_dwords() as usize]))],
                    views: &[View::TextureMips(SIZE, SIZE, MIPS, &texels), View::RawUav(4 * CASES.len() as u32)],
                    samplers: &[],
                    groups: [1, 1, 1],
                }).unwrap();
                let got: Vec<f32> = out[0].iter().copied().map(f32::from_bits).collect();
                for (i, &(mip, [x, y])) in CASES.iter().enumerate() {
                    let base = (SIZE >> mip) as i32 / 2;
                    assert_eq!(&got[i * 4..i * 4 + 4], &[mip as f32, (base + x) as f32, (base + y) as f32, 1.0],
                        "{name}, a16={a16}, nsa={nsa}, mip={mip}, offset={x},{y}");
                }
                eprintln!("{name}, a16={a16}, nsa={nsa}: {} explicit-LOD offset samples matched", CASES.len());
            }
        }
    }
}
