//! The render state in the register header of a 0x1c8 `DeserializeGraphicsPipelineStateX`
//! description (description words 1 and 2), decoded into what a host graphics pipeline needs.
//!
//! Decoding only: nothing here makes a pipeline. `crate::device` logs what this
//! makes of each call with `VICTORY_DECODE_1C8=1` in a diagnostics build, so a run can check
//! it against real descriptions before anything is built on it.
//!
//! The header offsets are lobomfz's (github.com/lobomfz/VIctory-xmem 109cdb56,
//! `victory-shader/src/native.rs` `header`, `primitive_header` and `render_state`), located over
//! 3,051 vertex + pixel shader and 7,132 primitive shader pipelines of a dump against their code.
//! Of the fields, lobomfz proved the blend state against the driver's own derivation of
//! `SX_MRTn_BLEND_OPT`; the rest follow AMD's public GFX10 register layouts (the field names
//! below are theirs), checked again here. What this adds to lobomfz's `render_state` and
//! `GraphicsState::from_render_state`:
//!
//! - every reason a header cannot be mapped, not only the first ([`Unmapped`]);
//! - wireframe, and a polygon offset only where its enable bits are set (lobomfz refuses any
//!   non-zero offset value), with D3D12's slope scale and clamp;
//! - colour writes off (`CB_COLOR_CONTROL.MODE` 0, a depth-only pass) and ROP3 codes D3D12 has
//!   as logic ops, both refused before;
//! - the stencil reference, which D3D12 sets at draw time;
//! - what the pixel shader exports and reads besides colour: depth, stencil reference and
//!   coverage exports, discard, conservative depth, the interpolation modes and system values
//!   it reads, and each input's flat, default and 16-bit settings;
//! - the vertex stage's point size, render target and viewport index outputs;
//! - the colour export format of each target, and whether `CB_TARGET_MASK` and
//!   `CB_SHADER_MASK` agree.
//!
//! It lives here rather than in victory-shader so that adding it leaves the translator's
//! source hash, and with it every shader cache, as it was.
//!
//! A primitive shader (NGG) pipeline's header has the pixel shader's registers and the render
//! state 0x54 bytes later than a vertex shader pipeline's from `SPI_PS_INPUT_ADDR` (+0x58) on;
//! the pixel shader's `RSRC1` and `RSRC2` are in the same place in both (lobomfz).

/// Where a vertex shader pipeline's header holds each register (lobomfz). In a primitive
/// shader pipeline's, every offset from [`SHIFTED_FROM`] on is [`PRIMITIVE_SHIFT`] later.
pub mod at {
    pub const VS_RSRC1: usize = 0x038;
    pub const VS_RSRC2: usize = 0x03c;
    pub const PS_RSRC1: usize = 0x04c;
    pub const PS_RSRC2: usize = 0x050;
    pub const PS_INPUT_ADDR: usize = 0x058;
    pub const PS_IN_CONTROL: usize = 0x05c;
    pub const Z_FORMAT: usize = 0x060;
    pub const DB_SHADER_CONTROL: usize = 0x068;
    pub const COL_FORMAT: usize = 0x070;
    pub const CB_SHADER_MASK: usize = 0x078;
    pub const CB_COLOR_CONTROL: usize = 0x07c;
    pub const VS_OUT_CONFIG: usize = 0x084;
    pub const POS_FORMAT: usize = 0x090;
    pub const PA_CL_VS_OUT_CNTL: usize = 0x098;
    pub const PA_CL_CLIP_CNTL: usize = 0x09c;
    pub const PA_SU_SC_MODE_CNTL: usize = 0x0a0;
    pub const POLY_OFFSET_CLAMP: usize = 0x0ac;
    pub const POLY_OFFSET_SCALE: usize = 0x0b0;
    pub const POLY_OFFSET_OFFSET: usize = 0x0b4;
    pub const DB_DEPTH_CONTROL: usize = 0x0b8;
    pub const DB_STENCIL_CONTROL: usize = 0x0bc;
    pub const DB_STENCILREFMASK: usize = 0x0c0;
    pub const DB_STENCILREFMASK_BF: usize = 0x0c4;
    pub const CB_TARGET_MASK: usize = 0x0cc;
    /// `CB_BLEND0..7_CONTROL`, a dword a target.
    pub const CB_BLEND_CONTROL: usize = 0x0d0;
    /// `SX_MRT0..7_BLEND_OPT`, a dword a target.
    pub const SX_BLEND_OPT: usize = 0x100;
    /// `SPI_PS_INPUT_CNTL_0`, a dword an input (`SPI_PS_IN_CONTROL.NUM_INTERP` of them).
    pub const PS_INPUT_CNTL: usize = 0x170;
    /// The first offset a primitive shader pipeline's header has [`PRIMITIVE_SHIFT`] later.
    pub const SHIFTED_FROM: usize = PS_INPUT_ADDR;
    pub const PRIMITIVE_SHIFT: usize = 0x54;
}

/// Which kind of pipeline a header is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Vertex and pixel shader.
    Vertex,
    /// Primitive shader (NGG) and pixel shader.
    Primitive,
}

/// The register at `offset` (a vertex shader pipeline's, [`at`]) in `header`.
pub fn register(header: &[u8], kind: Kind, offset: usize) -> Option<u32> {
    let offset = if kind == Kind::Primitive && offset >= at::SHIFTED_FROM {
        offset + at::PRIMITIVE_SHIFT
    } else {
        offset
    };
    let b = header.get(offset..offset.checked_add(4)?)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// The raw registers of the render state (lobomfz's `RenderState`, and the export and input
/// registers beside it).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Registers {
    pub blend: [u32; 8],
    pub blend_opt: [u32; 8],
    pub color_control: u32,
    pub target_mask: u32,
    pub shader_mask: u32,
    pub col_format: u32,
    pub z_format: u32,
    pub db_shader_control: u32,
    pub ps_input_addr: u32,
    pub ps_in_control: u32,
    pub vs_out_cntl: u32,
    pub clip_cntl: u32,
    pub mode_cntl: u32,
    /// `PA_SU_POLY_OFFSET_FRONT_CLAMP`, `_SCALE`, `_OFFSET` (floats' bits).
    pub poly_offset: [u32; 3],
    pub depth_control: u32,
    pub stencil_control: u32,
    pub stencil_ref_mask: u32,
    pub stencil_ref_mask_bf: u32,
}

impl Registers {
    /// The registers of `header`, `None` if it is too short for them.
    pub fn read(header: &[u8], kind: Kind) -> Option<Registers> {
        let r = |o| register(header, kind, o);
        let mut blend = [0; 8];
        let mut blend_opt = [0; 8];
        for t in 0..8 {
            blend[t] = r(at::CB_BLEND_CONTROL + 4 * t)?;
            blend_opt[t] = r(at::SX_BLEND_OPT + 4 * t)?;
        }
        Some(Registers {
            blend,
            blend_opt,
            color_control: r(at::CB_COLOR_CONTROL)?,
            target_mask: r(at::CB_TARGET_MASK)?,
            shader_mask: r(at::CB_SHADER_MASK)?,
            col_format: r(at::COL_FORMAT)?,
            z_format: r(at::Z_FORMAT)?,
            db_shader_control: r(at::DB_SHADER_CONTROL)?,
            ps_input_addr: r(at::PS_INPUT_ADDR)?,
            ps_in_control: r(at::PS_IN_CONTROL)?,
            vs_out_cntl: r(at::PA_CL_VS_OUT_CNTL)?,
            clip_cntl: r(at::PA_CL_CLIP_CNTL)?,
            mode_cntl: r(at::PA_SU_SC_MODE_CNTL)?,
            poly_offset: [
                r(at::POLY_OFFSET_CLAMP)?,
                r(at::POLY_OFFSET_SCALE)?,
                r(at::POLY_OFFSET_OFFSET)?,
            ],
            depth_control: r(at::DB_DEPTH_CONTROL)?,
            stencil_control: r(at::DB_STENCIL_CONTROL)?,
            stencil_ref_mask: r(at::DB_STENCILREFMASK)?,
            stencil_ref_mask_bf: r(at::DB_STENCILREFMASK_BF)?,
        })
    }
}

fn bits(v: u32, lo: u32, n: u32) -> u32 {
    (v >> lo) & ((1 << n) - 1)
}

fn bit(v: u32, at: u32) -> bool {
    v >> at & 1 == 1
}

/// A blend factor (`V_028780_BLEND_*`), named as D3D12 names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Factor {
    Zero,
    One,
    SrcColor,
    InvSrcColor,
    SrcAlpha,
    InvSrcAlpha,
    DestAlpha,
    InvDestAlpha,
    DestColor,
    InvDestColor,
    SrcAlphaSat,
    BlendFactor,
    InvBlendFactor,
    Src1Color,
    InvSrc1Color,
    Src1Alpha,
    InvSrc1Alpha,
    AlphaFactor,
    InvAlphaFactor,
}

impl Factor {
    fn from_raw(f: u32) -> Option<Factor> {
        Some(match f {
            0 => Factor::Zero,
            1 => Factor::One,
            2 => Factor::SrcColor,
            3 => Factor::InvSrcColor,
            4 => Factor::SrcAlpha,
            5 => Factor::InvSrcAlpha,
            6 => Factor::DestAlpha,
            7 => Factor::InvDestAlpha,
            8 => Factor::DestColor,
            9 => Factor::InvDestColor,
            10 => Factor::SrcAlphaSat,
            // 11, 12: BOTH_SRC_ALPHA, BOTH_INV_SRC_ALPHA (D3D9's), none in D3D12.
            13 => Factor::BlendFactor,
            14 => Factor::InvBlendFactor,
            15 => Factor::Src1Color,
            16 => Factor::InvSrc1Color,
            17 => Factor::Src1Alpha,
            18 => Factor::InvSrc1Alpha,
            19 => Factor::AlphaFactor,
            20 => Factor::InvAlphaFactor,
            _ => return None,
        })
    }
}

/// A blend function (`COMB_FCN`): `SRC_MINUS_DST` is D3D12's subtract, `DST_MINUS_SRC` its
/// reverse subtract.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    Add,
    Subtract,
    Min,
    Max,
    RevSubtract,
}

impl Op {
    fn from_raw(c: u32) -> Option<Op> {
        Some(match c {
            0 => Op::Add,
            1 => Op::Subtract,
            2 => Op::Min,
            3 => Op::Max,
            4 => Op::RevSubtract,
            _ => return None,
        })
    }
}

/// One target's blend (`CB_BLENDn_CONTROL`), `None` where `ENABLE` (bit 30) is clear.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Blend {
    pub src: Factor,
    pub dest: Factor,
    pub op: Op,
    pub src_alpha: Factor,
    pub dest_alpha: Factor,
    pub op_alpha: Op,
}

/// A colour export format (`SPI_SHADER_COL_FORMAT`, 4 bits a target).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Export {
    None,
    R32,
    Gr32,
    Ar32,
    Fp16,
    Unorm16,
    Snorm16,
    Uint16,
    Sint16,
    Abgr32,
    Other(u8),
}

impl Export {
    fn from_raw(f: u32) -> Export {
        match f {
            0 => Export::None,
            1 => Export::R32,
            2 => Export::Gr32,
            3 => Export::Ar32,
            4 => Export::Fp16,
            5 => Export::Unorm16,
            6 => Export::Snorm16,
            7 => Export::Uint16,
            8 => Export::Sint16,
            9 => Export::Abgr32,
            n => Export::Other(n as u8),
        }
    }
}

/// One render target slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Target {
    pub blend: Option<Blend>,
    /// `CB_TARGET_MASK`: the channels written (bit 0 red).
    pub write_mask: u8,
    /// `CB_SHADER_MASK`: the channels the pixel shader gives this slot.
    pub shader_mask: u8,
    /// The pixel shader's export for this slot.
    pub export: Export,
}

/// A logic op (`CB_COLOR_CONTROL.ROP3` other than copy), named as D3D12 names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogicOp {
    Clear,
    Set,
    CopyInverted,
    Noop,
    Invert,
    And,
    Nand,
    Or,
    Nor,
    Xor,
    Equiv,
    AndReverse,
    AndInverted,
    OrReverse,
    OrInverted,
}

impl LogicOp {
    /// The ROP3 code, as source (0xcc) and destination (0xaa) combine.
    fn from_rop3(rop: u32) -> Option<LogicOp> {
        Some(match rop {
            0x00 => LogicOp::Clear,
            0xff => LogicOp::Set,
            0x33 => LogicOp::CopyInverted,
            0xaa => LogicOp::Noop,
            0x55 => LogicOp::Invert,
            0x88 => LogicOp::And,
            0x77 => LogicOp::Nand,
            0xee => LogicOp::Or,
            0x11 => LogicOp::Nor,
            0x66 => LogicOp::Xor,
            0x99 => LogicOp::Equiv,
            0x44 => LogicOp::AndReverse,
            0x22 => LogicOp::AndInverted,
            0xdd => LogicOp::OrReverse,
            0xbb => LogicOp::OrInverted,
            _ => return None,
        })
    }
}

/// A fill mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fill {
    Solid,
    Wireframe,
}

/// Which faces are culled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cull {
    None,
    Front,
    Back,
}

/// The rasterizer (`PA_SU_SC_MODE_CNTL`, `PA_CL_CLIP_CNTL`, the polygon offset).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rasterizer {
    pub fill: Fill,
    pub cull: Cull,
    pub front_counter_clockwise: bool,
    pub depth_clip: bool,
    /// `DX_RASTERIZATION_KILL`: nothing is rasterized.
    pub discard: bool,
    pub provoking_last: bool,
    /// Where `POLY_OFFSET_FRONT_ENABLE` is set: D3D12's slope-scaled bias (the scale is in
    /// sixteenths), its clamp, and the constant term in the hardware's units, which depend on
    /// the depth format (not converted here).
    pub depth_bias: Option<DepthBias>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DepthBias {
    pub slope_scaled: f32,
    pub clamp: f32,
    pub constant_units: f32,
}

/// A comparison (`ZFUNC`, `STENCILFUNC`), named as D3D12 names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Compare {
    Never,
    Less,
    Equal,
    LessEqual,
    Greater,
    NotEqual,
    GreaterEqual,
    Always,
}

impl Compare {
    fn from_raw(f: u32) -> Compare {
        [
            Compare::Never,
            Compare::Less,
            Compare::Equal,
            Compare::LessEqual,
            Compare::Greater,
            Compare::NotEqual,
            Compare::GreaterEqual,
            Compare::Always,
        ][(f & 7) as usize]
    }
}

/// A stencil operation (`DB_STENCIL_CONTROL`), named as D3D12 names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StencilOp {
    Keep,
    Zero,
    Replace,
    IncrSat,
    DecrSat,
    Invert,
    Incr,
    Decr,
}

/// One face's stencil test.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StencilFace {
    pub fail: StencilOp,
    pub depth_fail: StencilOp,
    pub pass: StencilOp,
    pub func: Compare,
}

/// Depth and stencil (`DB_DEPTH_CONTROL`, `DB_STENCIL_CONTROL`, `DB_STENCILREFMASK[_BF]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Depth {
    pub test: bool,
    pub write: bool,
    pub func: Compare,
    pub stencil: bool,
    pub front: StencilFace,
    pub back: StencilFace,
    pub read_mask: u8,
    pub write_mask: u8,
    /// `STENCILTESTVAL`: D3D12 takes it at draw time (`OMSetStencilRef`).
    pub stencil_ref: u8,
}

/// `DB_SHADER_CONTROL.CONSERVATIVE_Z_EXPORT`: what the pixel shader promises of its depth.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConservativeDepth {
    Any,
    LessEqual,
    GreaterEqual,
}

/// An interpolation mode the pixel shader reads (`SPI_PS_INPUT_ADDR`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PsReads {
    pub perspective_sample: bool,
    pub perspective_center: bool,
    pub perspective_centroid: bool,
    pub perspective_pull_model: bool,
    pub linear_sample: bool,
    pub linear_center: bool,
    pub linear_centroid: bool,
    /// `SV_Position` channels x, y, z, w.
    pub position: [bool; 4],
    pub front_face: bool,
    /// `ANCILLARY`: the sample index and render target index.
    pub ancillary: bool,
    pub sample_coverage: bool,
}

/// One pixel shader input (`SPI_PS_INPUT_CNTL_n`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PsInput {
    /// The vertex stage's parameter it reads.
    pub offset: u8,
    pub flat: bool,
    /// `DEFAULT_VAL`, used where the offset names no parameter: 0 (0,0,0,0), 1 (0,0,0,1),
    /// 2 (1,1,1,0), 3 (1,1,1,1).
    pub default: u8,
    pub fp16: bool,
}

/// What the pixel shader exports and reads besides colour.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pixel {
    pub depth_export: bool,
    pub stencil_ref_export: bool,
    pub coverage_export: bool,
    /// `KILL_ENABLE`: the shader discards.
    pub discard: bool,
    pub conservative_depth: ConservativeDepth,
    /// `SPI_SHADER_Z_FORMAT`.
    pub z_export: Export,
    pub reads: PsReads,
    pub inputs: Vec<PsInput>,
    /// `SPI_PS_IN_CONTROL.PS_W32_EN`.
    pub wave32: bool,
}

/// What the vertex stage writes besides its parameters (`PA_CL_VS_OUT_CNTL`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VertexOut {
    pub clip_distances: u8,
    pub cull_distances: u8,
    pub point_size: bool,
    pub render_target_index: bool,
    pub viewport_index: bool,
}

/// Why a header's state has no D3D12 counterpart, or is not decoded yet. All of them are
/// listed, not only the first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Unmapped {
    /// A blend factor with no D3D12 counterpart (target, raw).
    BlendFactor(u8, u8),
    /// A blend function with no D3D12 counterpart (target, raw).
    BlendOp(u8, u8),
    /// `CB_COLOR_CONTROL.MODE` other than normal or off (raw).
    ColorMode(u8),
    /// A ROP3 code D3D12 has no logic op for (raw).
    Rop3(u8),
    /// A logic op and blending on one target: D3D12 has one or the other.
    LogicOpAndBlend,
    /// Both faces culled.
    BothFacesCulled,
    /// Points as polygon mode, or front and back drawn differently.
    PolygonMode,
    /// A polygon offset on back faces only, or set apart from the front's.
    PolygonOffsetFaces,
    /// Near and far depth clipping set apart.
    DepthClipApart,
    /// A depth bounds test (D3D12 has one, but as a separate state not decoded yet).
    DepthBounds,
    /// A stencil operation with no D3D12 counterpart (raw).
    StencilOp(u8),
    /// A stencil operation that adds or subtracts other than 1 (`STENCILOPVAL`).
    StencilStep(u8),
    /// Stencil masks that differ by face.
    StencilMasksByFace,
    /// `CB_TARGET_MASK` writes channels `CB_SHADER_MASK` does not give (target).
    TargetMaskBeyondShader(u8),
}

/// The decoded render state of a header.
#[derive(Debug, Clone, PartialEq)]
pub struct State {
    pub kind: Kind,
    pub targets: [Target; 8],
    /// Colour writes on (`CB_COLOR_CONTROL.MODE` normal, not 0).
    pub color_writes: bool,
    pub logic_op: Option<LogicOp>,
    pub rasterizer: Rasterizer,
    pub depth: Depth,
    pub pixel: Pixel,
    pub vertex: VertexOut,
    pub unmapped: Vec<Unmapped>,
}

fn stencil_op(o: u32, step: u32, unmapped: &mut Vec<Unmapped>) -> StencilOp {
    let op = match o {
        0 => StencilOp::Keep,
        1 => StencilOp::Zero,
        // REPLACE_TEST: the reference; REPLACE_OP (4) writes STENCILOPVAL instead.
        3 => StencilOp::Replace,
        5 => StencilOp::IncrSat,
        6 => StencilOp::DecrSat,
        7 => StencilOp::Invert,
        8 => StencilOp::Incr,
        9 => StencilOp::Decr,
        other => {
            unmapped.push(Unmapped::StencilOp(other as u8));
            return StencilOp::Keep;
        }
    };
    if matches!(o, 5 | 6 | 8 | 9) && step != 1 {
        unmapped.push(Unmapped::StencilStep(step as u8));
    }
    op
}

/// [`State`] from a 0x1c8 description's header, `None` if it is too short for the registers.
pub fn decode(header: &[u8], kind: Kind) -> Option<State> {
    let r = Registers::read(header, kind)?;
    let mut unmapped = Vec::new();

    // Colour: CB_COLOR_CONTROL MODE (bits 4-6) 0 off, 1 normal; ROP3 (16-23) 0xcc copy.
    let mode = bits(r.color_control, 4, 3);
    let color_writes = match mode {
        0 => false,
        1 => true,
        other => {
            unmapped.push(Unmapped::ColorMode(other as u8));
            true
        }
    };
    let rop = bits(r.color_control, 16, 8);
    let logic_op = if rop == 0xcc {
        None
    } else {
        let op = LogicOp::from_rop3(rop);
        if op.is_none() {
            unmapped.push(Unmapped::Rop3(rop as u8));
        }
        op
    };
    let mut exports = (0..8).map(|t| Export::from_raw(bits(r.col_format, 4 * t, 4)));
    let mut targets = [Target { blend: None, write_mask: 0, shader_mask: 0, export: Export::None }; 8];
    for (t, target) in targets.iter_mut().enumerate() {
        let b = r.blend[t];
        let write_mask = if color_writes { bits(r.target_mask, 4 * t as u32, 4) as u8 } else { 0 };
        let shader_mask = bits(r.shader_mask, 4 * t as u32, 4) as u8;
        if write_mask & !shader_mask != 0 {
            unmapped.push(Unmapped::TargetMaskBeyondShader(t as u8));
        }
        // CB_BLENDn_CONTROL: ENABLE is bit 30; bit 31 is DISABLE_ROP3, not blending off.
        let blend = bit(b, 30).then(|| {
            let mut factor = |f: u32| {
                Factor::from_raw(f).unwrap_or_else(|| {
                    unmapped.push(Unmapped::BlendFactor(t as u8, f as u8));
                    Factor::One
                })
            };
            let (src, dest) = (factor(bits(b, 0, 5)), factor(bits(b, 8, 5)));
            let (src_alpha, dest_alpha) =
                if bit(b, 29) { (factor(bits(b, 16, 5)), factor(bits(b, 24, 5))) } else { (src, dest) };
            let mut op = |c: u32| {
                Op::from_raw(c).unwrap_or_else(|| {
                    unmapped.push(Unmapped::BlendOp(t as u8, c as u8));
                    Op::Add
                })
            };
            let color_op = op(bits(b, 5, 3));
            let op_alpha = if bit(b, 29) { op(bits(b, 21, 3)) } else { color_op };
            Blend { src, dest, op: color_op, src_alpha, dest_alpha, op_alpha }
        });
        if blend.is_some() && logic_op.is_some() && write_mask != 0 {
            unmapped.push(Unmapped::LogicOpAndBlend);
        }
        *target = Target { blend, write_mask, shader_mask, export: exports.next().unwrap_or(Export::None) };
    }

    // PA_SU_SC_MODE_CNTL: CULL_FRONT 0, CULL_BACK 1, FACE 2 (set: clockwise front), POLY_MODE
    // 3-4 (1: dual), POLYMODE_FRONT_PTYPE 5-7 and _BACK_PTYPE 8-10 (0 points, 1 lines, 2
    // triangles), POLY_OFFSET_FRONT_ENABLE 11, _BACK_ 12, PROVOKING_VTX_LAST 19.
    let m = r.mode_cntl;
    let cull = match bits(m, 0, 2) {
        0 => Cull::None,
        1 => Cull::Front,
        2 => Cull::Back,
        _ => {
            unmapped.push(Unmapped::BothFacesCulled);
            Cull::None
        }
    };
    let fill = if bits(m, 3, 2) == 0 {
        Fill::Solid
    } else {
        let (front, back) = (bits(m, 5, 3), bits(m, 8, 3));
        if front != back || front == 0 {
            unmapped.push(Unmapped::PolygonMode);
        }
        if front == 1 { Fill::Wireframe } else { Fill::Solid }
    };
    let (front_offset, back_offset) = (bit(m, 11), bit(m, 12));
    if front_offset != back_offset {
        unmapped.push(Unmapped::PolygonOffsetFaces);
    }
    let depth_bias = front_offset.then(|| DepthBias {
        clamp: f32::from_bits(r.poly_offset[0]),
        slope_scaled: f32::from_bits(r.poly_offset[1]) / 16.0,
        constant_units: f32::from_bits(r.poly_offset[2]),
    });
    // PA_CL_CLIP_CNTL: DX_RASTERIZATION_KILL 22, ZCLIP_NEAR_DISABLE 26, ZCLIP_FAR_DISABLE 27.
    let c = r.clip_cntl;
    if bit(c, 26) != bit(c, 27) {
        unmapped.push(Unmapped::DepthClipApart);
    }
    let rasterizer = Rasterizer {
        fill,
        cull,
        front_counter_clockwise: !bit(m, 2),
        depth_clip: !bit(c, 26),
        discard: bit(c, 22),
        provoking_last: bit(m, 19),
        depth_bias,
    };

    // DB_DEPTH_CONTROL: STENCIL_ENABLE 0, Z_ENABLE 1, Z_WRITE_ENABLE 2, DEPTH_BOUNDS_ENABLE 3,
    // ZFUNC 4-6, BACKFACE_ENABLE 7, STENCILFUNC 8-10, STENCILFUNC_BF 20-22.
    // DB_STENCIL_CONTROL: STENCILFAIL 0-3, STENCILZPASS 4-7, STENCILZFAIL 8-11, the back face's
    // from 12. DB_STENCILREFMASK: STENCILTESTVAL 0-7, STENCILMASK 8-15, STENCILWRITEMASK
    // 16-23, STENCILOPVAL 24-31.
    let d = r.depth_control;
    if bit(d, 3) {
        unmapped.push(Unmapped::DepthBounds);
    }
    let stencil = bit(d, 0);
    let s = r.stencil_control;
    let step = bits(r.stencil_ref_mask, 24, 8);
    let face = |at: u32, func: u32, unmapped: &mut Vec<Unmapped>| {
        let mut op = |o| if stencil { stencil_op(o, step, unmapped) } else { stencil_op(o, 1, &mut Vec::new()) };
        StencilFace {
            fail: op(bits(s, at, 4)),
            pass: op(bits(s, at + 4, 4)),
            depth_fail: op(bits(s, at + 8, 4)),
            func: Compare::from_raw(func),
        }
    };
    let front = face(0, bits(d, 8, 3), &mut unmapped);
    let back = if bit(d, 7) { face(12, bits(d, 20, 3), &mut unmapped) } else { front };
    if stencil && r.stencil_ref_mask & 0x00ff_ff00 != r.stencil_ref_mask_bf & 0x00ff_ff00 {
        unmapped.push(Unmapped::StencilMasksByFace);
    }
    let depth = Depth {
        test: bit(d, 1),
        write: bit(d, 2),
        func: Compare::from_raw(bits(d, 4, 3)),
        stencil,
        front,
        back,
        read_mask: bits(r.stencil_ref_mask, 8, 8) as u8,
        write_mask: bits(r.stencil_ref_mask, 16, 8) as u8,
        stencil_ref: bits(r.stencil_ref_mask, 0, 8) as u8,
    };

    // DB_SHADER_CONTROL: Z_EXPORT_ENABLE 0, STENCIL_TEST_VAL_EXPORT_ENABLE 1, KILL_ENABLE 6,
    // MASK_EXPORT_ENABLE 8, CONSERVATIVE_Z_EXPORT 13-14 (1 less than, 2 greater than).
    // SPI_PS_INPUT_ADDR: PERSP_SAMPLE 0, _CENTER 1, _CENTROID 2, _PULL_MODEL 3, LINEAR_SAMPLE
    // 4, _CENTER 5, _CENTROID 6, POS_X..W_FLOAT 8-11, FRONT_FACE 12, ANCILLARY 13,
    // SAMPLE_COVERAGE 14. SPI_PS_IN_CONTROL: NUM_INTERP 0-5, PS_W32_EN 15.
    // SPI_PS_INPUT_CNTL_n: OFFSET 0-5, DEFAULT_VAL 8-9, FLAT_SHADE 10, FP16_INTERP_MODE 19.
    let sc = r.db_shader_control;
    let a = r.ps_input_addr;
    let reads = PsReads {
        perspective_sample: bit(a, 0),
        perspective_center: bit(a, 1),
        perspective_centroid: bit(a, 2),
        perspective_pull_model: bit(a, 3),
        linear_sample: bit(a, 4),
        linear_center: bit(a, 5),
        linear_centroid: bit(a, 6),
        position: [bit(a, 8), bit(a, 9), bit(a, 10), bit(a, 11)],
        front_face: bit(a, 12),
        ancillary: bit(a, 13),
        sample_coverage: bit(a, 14),
    };
    let inputs = (0..bits(r.ps_in_control, 0, 6) as usize)
        .map_while(|i| register(header, kind, at::PS_INPUT_CNTL + 4 * i))
        .map(|v| PsInput {
            offset: bits(v, 0, 6) as u8,
            default: bits(v, 8, 2) as u8,
            flat: bit(v, 10),
            fp16: bit(v, 19),
        })
        .collect();
    let pixel = Pixel {
        depth_export: bit(sc, 0),
        stencil_ref_export: bit(sc, 1),
        coverage_export: bit(sc, 8),
        discard: bit(sc, 6),
        conservative_depth: match bits(sc, 13, 2) {
            1 => ConservativeDepth::LessEqual,
            2 => ConservativeDepth::GreaterEqual,
            _ => ConservativeDepth::Any,
        },
        z_export: Export::from_raw(bits(r.z_format, 0, 4)),
        reads,
        inputs,
        wave32: bit(r.ps_in_control, 15),
    };

    // PA_CL_VS_OUT_CNTL: CLIP_DIST_ENA 0-7, CULL_DIST_ENA 8-15, USE_VTX_POINT_SIZE 16,
    // USE_VTX_RENDER_TARGET_INDX 18, USE_VTX_VIEWPORT_INDX 19.
    let v = r.vs_out_cntl;
    let vertex = VertexOut {
        clip_distances: bits(v, 0, 8) as u8,
        cull_distances: bits(v, 8, 8) as u8,
        point_size: bit(v, 16),
        render_target_index: bit(v, 18),
        viewport_index: bit(v, 19),
    };

    unmapped.sort_unstable();
    unmapped.dedup();
    Some(State { kind, targets, color_writes, logic_op, rasterizer, depth, pixel, vertex, unmapped })
}

impl State {
    /// One line for a log: the parts a run would check against what it sees.
    pub fn summary(&self) -> String {
        let targets: Vec<String> = self
            .targets
            .iter()
            .enumerate()
            .filter(|(_, t)| t.write_mask != 0 || t.export != Export::None)
            .map(|(i, t)| {
                let blend = t.blend.map_or("opaque".to_string(), |b| {
                    format!("{:?} {:?} {:?} / {:?} {:?} {:?}", b.src, b.op, b.dest, b.src_alpha, b.op_alpha, b.dest_alpha)
                });
                format!("rt{i} {:?} mask {:#x} {blend}", t.export, t.write_mask)
            })
            .collect();
        let d = &self.depth;
        let depth = if d.test || d.write || d.stencil {
            format!(
                "depth {}{} {:?}{}",
                if d.test { "test" } else { "" },
                if d.write { "+write" } else { "" },
                d.func,
                if d.stencil { format!(" stencil {:?} ref {}", d.front, d.stencil_ref) } else { String::new() }
            )
        } else {
            "no depth".to_string()
        };
        let r = &self.rasterizer;
        format!(
            "{:?} [{}] {depth} {:?} cull {:?} {} clip {}{}{}{} ps inputs {}{}{} unmapped {:?}",
            self.kind,
            targets.join(", "),
            r.fill,
            r.cull,
            if r.front_counter_clockwise { "ccw" } else { "cw" },
            r.depth_clip,
            r.depth_bias.map_or(String::new(), |b| format!(" bias {b:?}")),
            if r.discard { " raster-kill" } else { "" },
            self.logic_op.map_or(String::new(), |o| format!(" logic {o:?}")),
            self.pixel.inputs.len(),
            if self.pixel.discard { " discard" } else { "" },
            if self.pixel.depth_export { " depth-export" } else { "" },
            self.unmapped,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A header of `len` zero bytes with `regs` (offset, value) written in.
    fn header(len: usize, regs: &[(usize, u32)]) -> Vec<u8> {
        let mut h = vec![0u8; len];
        for &(at, v) in regs {
            h[at..at + 4].copy_from_slice(&v.to_le_bytes());
        }
        h
    }

    /// The colour state every working pipeline has: normal mode, ROP3 copy.
    const NORMAL: u32 = 1 << 4 | 0xcc << 16;

    #[test]
    fn lobomfz_blend_and_depth_values_decode_as_amd_lays_them_out() {
        // lobomfz's test values: target 1 blends, depth tests greater-equal.
        let h = header(
            0x184,
            &[
                (at::CB_COLOR_CONTROL, NORMAL),
                (at::CB_TARGET_MASK, 0xff),
                (at::CB_SHADER_MASK, 0xff),
                (at::CB_BLEND_CONTROL, 0x8000_0000),
                (at::CB_BLEND_CONTROL + 4, 0xe501_0504),
                (at::DB_DEPTH_CONTROL, 0x0070_07e2),
            ],
        );
        let s = decode(&h, Kind::Vertex).unwrap();
        // 0x80000000: DISABLE_ROP3 alone, no blending.
        assert_eq!(s.targets[0].blend, None);
        assert_eq!(
            s.targets[1].blend,
            Some(Blend {
                src: Factor::SrcAlpha,
                dest: Factor::InvSrcAlpha,
                op: Op::Add,
                src_alpha: Factor::One,
                dest_alpha: Factor::InvSrcAlpha,
                op_alpha: Op::Add,
            })
        );
        assert!(s.depth.test && !s.depth.write && !s.depth.stencil);
        assert_eq!(s.depth.func, Compare::GreaterEqual);
        assert_eq!(s.unmapped, vec![]);
    }

    #[test]
    fn blend_functions_follow_amd_order() {
        // COMB_FCN 2 MIN, 3 MAX, 4 DST_MINUS_SRC (D3D12's reverse subtract).
        for (comb, op) in [(1, Op::Subtract), (2, Op::Min), (3, Op::Max), (4, Op::RevSubtract)] {
            let h = header(0x184, &[(at::CB_COLOR_CONTROL, NORMAL), (at::CB_BLEND_CONTROL, 1 << 30 | comb << 5 | 1 | 1 << 8)]);
            let b = decode(&h, Kind::Vertex).unwrap().targets[0].blend.unwrap();
            assert_eq!((b.op, b.op_alpha), (op, op));
        }
        let h = header(0x184, &[(at::CB_COLOR_CONTROL, NORMAL), (at::CB_BLEND_CONTROL, 1 << 30 | 5 << 5 | 11)]);
        assert_eq!(
            decode(&h, Kind::Vertex).unwrap().unmapped,
            vec![Unmapped::BlendFactor(0, 11), Unmapped::BlendOp(0, 5)]
        );
    }

    #[test]
    fn the_rasterizer_reads_cull_from_the_low_bits_and_wireframe_from_poly_mode() {
        // CULL_BACK, FACE (clockwise front).
        let h = header(0x184, &[(at::CB_COLOR_CONTROL, NORMAL), (at::PA_SU_SC_MODE_CNTL, 0b110)]);
        let r = decode(&h, Kind::Vertex).unwrap().rasterizer;
        assert_eq!((r.cull, r.front_counter_clockwise, r.fill), (Cull::Back, false, Fill::Solid));
        // POLY_MODE dual, lines both faces.
        let h = header(0x184, &[(at::CB_COLOR_CONTROL, NORMAL), (at::PA_SU_SC_MODE_CNTL, 1 << 3 | 1 << 5 | 1 << 8)]);
        let s = decode(&h, Kind::Vertex).unwrap();
        assert_eq!((s.rasterizer.fill, s.unmapped.clone()), (Fill::Wireframe, vec![]));
        let h = header(0x184, &[(at::CB_COLOR_CONTROL, NORMAL), (at::PA_SU_SC_MODE_CNTL, 3)]);
        assert_eq!(decode(&h, Kind::Vertex).unwrap().unmapped, vec![Unmapped::BothFacesCulled]);
    }

    #[test]
    fn a_polygon_offset_counts_only_where_enabled() {
        let values = [(at::POLY_OFFSET_CLAMP, 0.5f32.to_bits()), (at::POLY_OFFSET_SCALE, 32.0f32.to_bits()), (at::POLY_OFFSET_OFFSET, 4.0f32.to_bits())];
        let mut regs = vec![(at::CB_COLOR_CONTROL, NORMAL)];
        regs.extend(values);
        // Values without the enable bits: no bias, nothing refused (lobomfz refused these).
        let s = decode(&header(0x184, &regs), Kind::Vertex).unwrap();
        assert_eq!((s.rasterizer.depth_bias, s.unmapped), (None, vec![]));
        regs.push((at::PA_SU_SC_MODE_CNTL, 1 << 11 | 1 << 12));
        let b = decode(&header(0x184, &regs), Kind::Vertex).unwrap().rasterizer.depth_bias.unwrap();
        assert_eq!((b.clamp, b.slope_scaled, b.constant_units), (0.5, 2.0, 4.0));
    }

    #[test]
    fn stencil_faces_ops_and_reference() {
        // Stencil and back face on; front always/replace on pass, back equal/incr-sat on pass.
        let depth = 1 | 1 << 1 | 1 << 7 | 7 << 8 | 2 << 20;
        let stencil = 3 << 4 | 5 << 16;
        let h = header(
            0x184,
            &[
                (at::CB_COLOR_CONTROL, NORMAL),
                (at::DB_DEPTH_CONTROL, depth),
                (at::DB_STENCIL_CONTROL, stencil),
                (at::DB_STENCILREFMASK, 1 << 24 | 0xf0 << 16 | 0x0f << 8 | 0x42),
                (at::DB_STENCILREFMASK_BF, 1 << 24 | 0xf0 << 16 | 0x0f << 8),
            ],
        );
        let s = decode(&h, Kind::Vertex).unwrap();
        let d = s.depth;
        assert_eq!((d.front.func, d.front.pass), (Compare::Always, StencilOp::Replace));
        assert_eq!((d.back.func, d.back.pass, d.back.fail), (Compare::Equal, StencilOp::IncrSat, StencilOp::Keep));
        assert_eq!((d.read_mask, d.write_mask, d.stencil_ref), (0x0f, 0xf0, 0x42));
        assert_eq!(s.unmapped, vec![]);
        // An increment by 2 has no D3D12 counterpart.
        let h = header(
            0x184,
            &[(at::CB_COLOR_CONTROL, NORMAL), (at::DB_DEPTH_CONTROL, 1), (at::DB_STENCIL_CONTROL, 5 << 4), (at::DB_STENCILREFMASK, 2 << 24), (at::DB_STENCILREFMASK_BF, 2 << 24)],
        );
        assert_eq!(decode(&h, Kind::Vertex).unwrap().unmapped, vec![Unmapped::StencilStep(2)]);
    }

    #[test]
    fn colour_off_and_logic_ops_are_decoded_not_refused() {
        // MODE 0 with a target mask: a depth-only pass, nothing written.
        let h = header(0x184, &[(at::CB_COLOR_CONTROL, 0xcc << 16), (at::CB_TARGET_MASK, 0xf)]);
        let s = decode(&h, Kind::Vertex).unwrap();
        assert!(!s.color_writes);
        assert_eq!((s.targets[0].write_mask, s.unmapped.clone()), (0, vec![]));
        let h = header(0x184, &[(at::CB_COLOR_CONTROL, 1 << 4 | 0x66 << 16)]);
        assert_eq!(decode(&h, Kind::Vertex).unwrap().logic_op, Some(LogicOp::Xor));
        let h = header(0x184, &[(at::CB_COLOR_CONTROL, 1 << 4 | 0x12 << 16)]);
        assert_eq!(decode(&h, Kind::Vertex).unwrap().unmapped, vec![Unmapped::Rop3(0x12)]);
    }

    #[test]
    fn targets_carry_their_export_format_and_masks_are_checked() {
        let h = header(
            0x184,
            &[
                (at::CB_COLOR_CONTROL, NORMAL),
                (at::COL_FORMAT, 4 | 9 << 4),
                (at::CB_SHADER_MASK, 0x0f | 0x0f << 4),
                (at::CB_TARGET_MASK, 0x0f | 0xff << 4),
            ],
        );
        let s = decode(&h, Kind::Vertex).unwrap();
        assert_eq!((s.targets[0].export, s.targets[1].export, s.targets[2].export), (Export::Fp16, Export::Abgr32, Export::None));
        // Target 2 writes what the shader does not give it.
        assert_eq!(s.unmapped, vec![Unmapped::TargetMaskBeyondShader(2)]);
    }

    #[test]
    fn pixel_shader_exports_reads_and_inputs() {
        let h = header(
            0x184,
            &[
                (at::CB_COLOR_CONTROL, NORMAL),
                (at::DB_SHADER_CONTROL, 1 | 1 << 6 | 2 << 13),
                (at::Z_FORMAT, 1),
                (at::PS_INPUT_ADDR, 1 << 1 | 1 << 8 | 1 << 9 | 1 << 12),
                (at::PS_IN_CONTROL, 2 | 1 << 15),
                (at::PS_INPUT_CNTL, 0),
                (at::PS_INPUT_CNTL + 4, 1 | 1 << 10 | 3 << 8 | 1 << 19),
            ],
        );
        let p = decode(&h, Kind::Vertex).unwrap().pixel;
        assert!(p.depth_export && p.discard && p.wave32 && !p.coverage_export);
        assert_eq!((p.conservative_depth, p.z_export), (ConservativeDepth::GreaterEqual, Export::R32));
        assert!(p.reads.perspective_center && p.reads.position[0] && p.reads.position[1] && p.reads.front_face);
        assert!(!p.reads.linear_center && !p.reads.position[2]);
        assert_eq!(
            p.inputs,
            vec![
                PsInput { offset: 0, flat: false, default: 0, fp16: false },
                PsInput { offset: 1, flat: true, default: 3, fp16: true },
            ]
        );
    }

    #[test]
    fn a_primitive_pipeline_has_its_state_0x54_later() {
        let shifted = |o: usize| o + at::PRIMITIVE_SHIFT;
        let h = header(
            0x1e0,
            &[
                // In a primitive pipeline's place for RSRC1: not shifted.
                (at::PS_RSRC1, 0x1234),
                (shifted(at::CB_COLOR_CONTROL), NORMAL),
                (shifted(at::PA_SU_SC_MODE_CNTL), 2),
                (shifted(at::DB_DEPTH_CONTROL), 1 << 1 | 1 << 2 | 3 << 4),
                // What a vertex pipeline's header would hold there.
                (at::PA_SU_SC_MODE_CNTL, 1),
            ],
        );
        assert_eq!(register(&h, Kind::Primitive, at::PS_RSRC1), Some(0x1234));
        let s = decode(&h, Kind::Primitive).unwrap();
        assert_eq!((s.rasterizer.cull, s.depth.func, s.depth.write), (Cull::Back, Compare::LessEqual, true));
        assert_eq!(decode(&h, Kind::Vertex).unwrap().rasterizer.cull, Cull::Front);
    }

    #[test]
    fn a_short_header_is_not_decoded() {
        assert_eq!(decode(&[0; 0x100], Kind::Vertex), None);
        assert!(decode(&[0; 0x120], Kind::Vertex).is_some());
        assert_eq!(decode(&[0; 0x120], Kind::Primitive), None);
    }

    #[test]
    fn vertex_outputs_and_the_summary() {
        let h = header(0x184, &[(at::CB_COLOR_CONTROL, NORMAL), (at::PA_CL_VS_OUT_CNTL, 0x3 | 0x4 << 8 | 1 << 16 | 1 << 18)]);
        let s = decode(&h, Kind::Vertex).unwrap();
        assert_eq!(
            s.vertex,
            VertexOut { clip_distances: 0x3, cull_distances: 0x4, point_size: true, render_target_index: true, viewport_index: false }
        );
        assert!(s.summary().starts_with("Vertex [] no depth Solid cull None ccw clip true"));
    }
}
