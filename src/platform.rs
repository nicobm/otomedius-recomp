//! Pure-Rust Wayland window, GPU presentation (`winit` + `wgpu`), input
//! (keyboard, mouse/touch, Linux `/dev/input/js*` gamepad), and PulseAudio/PipeWire
//! audio (`oxisound-pulse`). Zero C dependencies or SDL3.

#![forbid(unsafe_code)]

use crate::abi::{self, PadState, TouchState};
use oxisound_core::{AudioDevice, OutputStream, StreamConfig};
use oxisound_pulse::{PulseDevice, PulseOutputStream};
use std::collections::HashSet;
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalSize};
use winit::event::{ElementState, MouseButton, TouchPhase, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::platform::pump_events::{EventLoopExtPumpEvents, PumpStatus};
use winit::window::{Fullscreen, Window, WindowId};

#[derive(Clone, Copy, Default)]
struct Rect {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

const WGSL_SHADER: &str = r#"
struct RectUniform {
    rect: vec4<f32>,
};

@group(0) @binding(0)
var<uniform> u_rect: RectUniform;
@group(0) @binding(1)
var u_tex: texture_2d<f32>;
@group(0) @binding(2)
var u_samp: sampler;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> VsOut {
    var corners = array<vec2<f32>, 4>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 1.0),
    );
    let c = corners[idx];
    let x = mix(u_rect.rect.x, u_rect.rect.z, c.x);
    let y = mix(u_rect.rect.y, u_rect.rect.w, c.y);
    var out: VsOut;
    out.pos = vec4<f32>(x, y, 0.0, 1.0);
    out.uv = c;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    return textureSample(u_tex, u_samp, in.uv);
}
"#;

struct GpuQuad {
    uniform: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    texture: wgpu::Texture,
    w: u32,
    h: u32,
}

struct Gpu {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    pipeline: wgpu::RenderPipeline,
    bgl: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    game: Option<GpuQuad>,
    bezel: Option<GpuQuad>,
    adapter_name: String,
}

impl Gpu {
    fn new(window: Arc<Window>, win_w: u32, win_h: u32) -> Option<Self> {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::VULKAN | wgpu::Backends::GL,
            ..Default::default()
        });
        let surface = instance.create_surface(window).ok()?;
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
        }))
        .or_else(|_| {
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::LowPower,
                compatible_surface: Some(&surface),
                force_fallback_adapter: true,
            }))
        })
        .ok()?;
        let adapter_name = adapter.get_info().name;
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("otomedius-device"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::downlevel_webgl2_defaults()
                .using_resolution(adapter.limits()),
            memory_hints: wgpu::MemoryHints::Performance,
            trace: wgpu::Trace::Off,
        }))
        .ok()?;

        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| !f.is_srgb())
            .unwrap_or(caps.formats[0]);
        let present_mode = if caps.present_modes.contains(&wgpu::PresentMode::Fifo) {
            wgpu::PresentMode::Fifo
        } else {
            caps.present_modes[0]
        };
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: win_w.max(1),
            height: win_h.max(1),
            present_mode,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &config);

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("otomedius-quad"),
            source: wgpu::ShaderSource::Wgsl(WGSL_SHADER.into()),
        });
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("quad-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("quad-layout"),
            bind_group_layouts: &[&bgl],
            push_constant_ranges: &[],
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("quad-pipeline"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("quad-sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        Some(Self {
            surface,
            device,
            queue,
            config,
            pipeline,
            bgl,
            sampler,
            game: None,
            bezel: None,
            adapter_name,
        })
    }

    fn make_quad(&self, w: u32, h: u32, format: wgpu::TextureFormat) -> GpuQuad {
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("quad-tex"),
            size: wgpu::Extent3d {
                width: w.max(1),
                height: h.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let uniform = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("quad-rect"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("quad-bg"),
            layout: &self.bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        });
        GpuQuad {
            uniform,
            bind_group,
            texture,
            w,
            h,
        }
    }

    fn resize(&mut self, w: u32, h: u32) {
        if w > 0 && h > 0 && (self.config.width != w || self.config.height != h) {
            self.config.width = w;
            self.config.height = h;
            self.surface.configure(&self.device, &self.config);
        }
    }

    fn upload_quad(quad: &GpuQuad, queue: &wgpu::Queue, bytes: &[u8]) {
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &quad.texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            bytes,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(quad.w * 4),
                rows_per_image: Some(quad.h),
            },
            wgpu::Extent3d {
                width: quad.w,
                height: quad.h,
                depth_or_array_layers: 1,
            },
        );
    }

    fn write_rect(&self, quad: &GpuQuad, rect: Rect) {
        let sw = self.config.width.max(1) as f32;
        let sh = self.config.height.max(1) as f32;
        let x0 = (rect.x / sw) * 2.0 - 1.0;
        let x1 = ((rect.x + rect.w) / sw) * 2.0 - 1.0;
        let y0 = 1.0 - (rect.y / sh) * 2.0;
        let y1 = 1.0 - ((rect.y + rect.h) / sh) * 2.0;
        let vals = [x0, y0, x1, y1];
        let mut bytes = [0u8; 16];
        for (i, v) in vals.iter().enumerate() {
            bytes[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
        }
        self.queue.write_buffer(&quad.uniform, 0, &bytes);
    }

    fn render_frame(&mut self, game_rect: Rect, bezel_rect: Rect, overlay: bool, clear: u32) {
        let output = match self.surface.get_current_texture() {
            Ok(frame) => frame,
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                self.surface.configure(&self.device, &self.config);
                return;
            }
            Err(_) => return,
        };
        if let Some(ref b) = self.bezel {
            self.write_rect(b, bezel_rect);
        }
        if let Some(ref g) = self.game {
            let dst = if self.bezel.is_some() {
                game_rect
            } else {
                Rect {
                    x: 0.0,
                    y: 0.0,
                    w: self.config.width as f32,
                    h: self.config.height as f32,
                }
            };
            self.write_rect(g, dst);
        }

        let view = output
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("present-encoder"),
            });
        let r = ((clear >> 16) & 0xFF) as f64 / 255.0;
        let g = ((clear >> 8) & 0xFF) as f64 / 255.0;
        let b = (clear & 0xFF) as f64 / 255.0;
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("present-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a: 1.0 }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                occlusion_query_set: None,
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.pipeline);
            if !overlay {
                if let Some(ref bez) = self.bezel {
                    pass.set_bind_group(0, &bez.bind_group, &[]);
                    pass.draw(0..4, 0..1);
                }
            }
            if let Some(ref game) = self.game {
                pass.set_bind_group(0, &game.bind_group, &[]);
                pass.draw(0..4, 0..1);
            }
            if overlay {
                if let Some(ref bez) = self.bezel {
                    pass.set_bind_group(0, &bez.bind_group, &[]);
                    pass.draw(0..4, 0..1);
                }
            }
        }
        self.queue.submit(std::iter::once(encoder.finish()));
        output.present();
    }
}

#[derive(Default)]
struct Joysticks {
    dev: Option<File>,
    axes: [i16; 8],
    buttons: u32,
    next_scan: Option<Instant>,
}

impl Joysticks {
    fn poll(&mut self) {
        if self.dev.is_none() {
            let now = Instant::now();
            if self.next_scan.is_some_and(|t| now < t) {
                return;
            }
            self.next_scan = Some(now + Duration::from_secs(2));
            for i in 0..4 {
                let path = format!("/dev/input/js{i}");
                if let Ok(file) = OpenOptions::new()
                    .read(true)
                    .custom_flags(0x800 /* O_NONBLOCK */)
                    .open(&path)
                {
                    self.dev = Some(file);
                    self.axes = [0; 8];
                    self.buttons = 0;
                    break;
                }
            }
        }
        let Some(file) = self.dev.as_mut() else {
            return;
        };
        let mut buf = [0u8; 8];
        loop {
            match file.read_exact(&mut buf) {
                Ok(()) => {
                    let val = i16::from_le_bytes([buf[4], buf[5]]);
                    let kind = buf[6] & !0x80;
                    let num = buf[7] as usize;
                    if kind == 1 && num < 32 {
                        if val != 0 {
                            self.buttons |= 1u32 << num;
                        } else {
                            self.buttons &= !(1u32 << num);
                        }
                    } else if kind == 2 && num < self.axes.len() {
                        self.axes[num] = val;
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(_) => {
                    self.dev = None;
                    self.axes = [0; 8];
                    self.buttons = 0;
                    break;
                }
            }
        }
    }

    fn btn(&self, i: u32) -> bool {
        (self.buttons & (1u32 << i)) != 0
    }
}

struct AppHandler {
    window: Option<Arc<Window>>,
    gpu: Option<Gpu>,
    headless: bool,
    init_win_w: i32,
    init_win_h: i32,
    fullscreen: bool,
    keys: HashSet<KeyCode>,
    phys_w: i32,
    phys_h: i32,
    scale_x: f32,
    scale_y: f32,
    touch_x: f32,
    touch_y: f32,
    touch_pressed: i32,
    touch_pressure: i32,
    pen_seen: bool,
    game_dst: Rect,
    game_w: i32,
    game_h: i32,
    quit_requested: bool,
}

impl Default for AppHandler {
    fn default() -> Self {
        Self {
            window: None,
            gpu: None,
            headless: false,
            init_win_w: 1366,
            init_win_h: 768,
            fullscreen: false,
            keys: HashSet::new(),
            phys_w: 1366,
            phys_h: 768,
            scale_x: 1.0,
            scale_y: 1.0,
            touch_x: 0.0,
            touch_y: 0.0,
            touch_pressed: 0,
            touch_pressure: 0,
            pen_seen: false,
            game_dst: Rect::default(),
            game_w: 1024,
            game_h: 768,
            quit_requested: false,
        }
    }
}

impl AppHandler {
    fn map_touch(&self, px: f32, py: f32) -> (f32, f32) {
        let (x, y) = if self.game_dst.w > 0.0 && self.game_dst.h > 0.0 {
            (
                (px - self.game_dst.x) / self.game_dst.w,
                (py - self.game_dst.y) / self.game_dst.h,
            )
        } else {
            (
                px / self.game_w.max(1) as f32,
                py / self.game_h.max(1) as f32,
            )
        };
        (x.clamp(0.0, 1.0), y.clamp(0.0, 1.0))
    }
}

impl ApplicationHandler for AppHandler {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.headless || self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title("Otomedius")
            .with_inner_size(LogicalSize::new(self.init_win_w, self.init_win_h))
            .with_resizable(true);
        let Ok(win) = event_loop.create_window(attrs) else {
            eprintln!("platform: winit create_window failed");
            return;
        };
        if self.fullscreen {
            win.set_fullscreen(Some(Fullscreen::Borderless(None)));
        }
        let win = Arc::new(win);
        let psize = win.inner_size();
        let scale = win.scale_factor() as f32;
        self.phys_w = psize.width.max(1) as i32;
        self.phys_h = psize.height.max(1) as i32;
        self.scale_x = scale;
        self.scale_y = scale;
        self.gpu = Gpu::new(Arc::clone(&win), psize.width, psize.height);
        self.window = Some(win);
    }

    fn window_event(
        &mut self,
        _event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        match event {
            WindowEvent::CloseRequested => {
                self.quit_requested = true;
            }
            WindowEvent::Resized(PhysicalSize { width, height }) => {
                if width > 0 && height > 0 {
                    self.phys_w = width as i32;
                    self.phys_h = height as i32;
                    if let Some(ref mut gpu) = self.gpu {
                        gpu.resize(width, height);
                    }
                }
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                self.scale_x = scale_factor as f32;
                self.scale_y = scale_factor as f32;
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(code) = event.physical_key {
                    match event.state {
                        ElementState::Pressed => {
                            if code == KeyCode::Escape {
                                self.quit_requested = true;
                            } else if code == KeyCode::F11 && !event.repeat {
                                self.fullscreen = !self.fullscreen;
                                if let Some(ref win) = self.window {
                                    win.set_fullscreen(if self.fullscreen {
                                        Some(Fullscreen::Borderless(None))
                                    } else {
                                        None
                                    });
                                    if !self.fullscreen {
                                        let _ = win.request_inner_size(LogicalSize::new(
                                            self.init_win_w,
                                            self.init_win_h,
                                        ));
                                    }
                                }
                            }
                            self.keys.insert(code);
                        }
                        ElementState::Released => {
                            self.keys.remove(&code);
                        }
                    }
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                if !self.pen_seen {
                    let (x, y) = self.map_touch(position.x as f32, position.y as f32);
                    self.touch_x = x;
                    self.touch_y = y;
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                if !self.pen_seen && button == MouseButton::Left {
                    match state {
                        ElementState::Pressed => {
                            self.touch_pressed = 1;
                            self.touch_pressure = 255;
                        }
                        ElementState::Released => {
                            self.touch_pressed = 0;
                            self.touch_pressure = 0;
                        }
                    }
                }
            }
            WindowEvent::Touch(t) => {
                self.pen_seen = true;
                let (x, y) = self.map_touch(t.location.x as f32, t.location.y as f32);
                self.touch_x = x;
                self.touch_y = y;
                match t.phase {
                    TouchPhase::Started => {
                        self.touch_pressed = 1;
                        self.touch_pressure = 255;
                    }
                    TouchPhase::Ended | TouchPhase::Cancelled => {
                        self.touch_pressed = 0;
                        self.touch_pressure = 0;
                    }
                    TouchPhase::Moved => {}
                }
            }
            _ => {}
        }
    }
}

struct State {
    ready: bool,
    headless: bool,
    app: AppHandler,
    joysticks: Joysticks,
    w: i32,
    h: i32,
    clear: u32,
    fb_w: i32,
    fb_h: i32,
    bezel_rgba: Option<(u32, u32, Vec<u8>)>,
    bezel_w: i32,
    bezel_h: i32,
    bezel_dst: Rect,
    game_dst: Rect,
    hole: Rect,
    overlay: bool,
    presents: u32,
}

impl Default for State {
    fn default() -> Self {
        Self {
            ready: false,
            headless: false,
            app: AppHandler::default(),
            joysticks: Joysticks::default(),
            w: 1024,
            h: 768,
            clear: 0xFF00_0000,
            fb_w: 0,
            fb_h: 0,
            bezel_rgba: None,
            bezel_w: 0,
            bezel_h: 0,
            bezel_dst: Rect::default(),
            game_dst: Rect::default(),
            hole: Rect::default(),
            overlay: false,
            presents: 0,
        }
    }
}

struct AudioState {
    dummy: bool,
    stream: Option<PulseOutputStream>,
    rate: i32,
    channels: i32,
    dropped: u32,
    dump: Option<File>,
}

impl Default for AudioState {
    fn default() -> Self {
        Self {
            dummy: false,
            stream: None,
            rate: 0,
            channels: 0,
            dropped: 0,
            dump: None,
        }
    }
}

static STATE: OnceLock<Mutex<State>> = OnceLock::new();
static AUDIO: OnceLock<Mutex<AudioState>> = OnceLock::new();
thread_local! {
    static EVENT_LOOP: std::cell::RefCell<Option<EventLoop<()>>> =
        const { std::cell::RefCell::new(None) };
}

fn state() -> &'static Mutex<State> {
    STATE.get_or_init(|| Mutex::new(State::default()))
}
fn audio_state() -> &'static Mutex<AudioState> {
    AUDIO.get_or_init(|| Mutex::new(AudioState::default()))
}
fn log(msg: &str) {
    abi::log(msg);
}
fn env(name: &str) -> Option<String> {
    std::env::var_os(name).map(|v| v.to_string_lossy().into_owned())
}
fn flag(name: &str) -> bool {
    env(name)
        .map(|v| !v.is_empty() && v.as_str() != "0")
        .unwrap_or(false)
}
fn path_env(name: &str) -> Option<String> {
    env(name).filter(|v| !v.is_empty() && v.as_str() != "0")
}

fn is_headless() -> bool {
    flag("OTOMEDIUS_HEADLESS")
        || flag("OTOMEDIUS_NORENDER")
        || env("SDL_VIDEODRIVER").as_deref() == Some("offscreen")
        || env("WAYLAND_DISPLAY").is_none_or(|v| v.is_empty())
}

fn is_audio_dummy() -> bool {
    flag("OTOMEDIUS_NOAUDIO") || env("SDL_AUDIODRIVER").as_deref() == Some("dummy")
}

fn bezel_choose() -> Option<String> {
    match env("OTOMEDIUS_BEZEL") {
        Some(value) if value == "0" || value == "off" => {
            log("platform: bezel disabled by OTOMEDIUS_BEZEL");
            None
        }
        Some(value) if !value.is_empty() => {
            if Path::new(&value).is_file() {
                Some(value)
            } else {
                log(&format!("platform: OTOMEDIUS_BEZEL={value} is not readable"));
                None
            }
        }
        _ => {
            let in_game = format!("{}/bezel.png", abi::game_dir());
            if Path::new(&in_game).is_file() {
                Some(in_game)
            } else if Path::new("bezel.png").is_file() {
                Some("bezel.png".to_owned())
            } else {
                None
            }
        }
    }
}

fn load_bezel_png(path: &str) -> Option<(u32, u32, Vec<u8>)> {
    let file = File::open(path).ok()?;
    let mut decoder = png::Decoder::new(std::io::BufReader::new(file));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0u8; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let bytes = &buf[..info.buffer_size()];
    let rgba = match info.color_type {
        png::ColorType::Rgba => bytes.to_vec(),
        png::ColorType::Rgb => bytes
            .chunks_exact(3)
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect(),
        png::ColorType::GrayscaleAlpha => bytes
            .chunks_exact(2)
            .flat_map(|p| [p[0], p[0], p[0], p[1]])
            .collect(),
        png::ColorType::Grayscale => bytes.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        _ => return None,
    };
    Some((info.width, info.height, rgba))
}

fn bezel_open(path: &str, w: i32, h: i32, image: &[u8]) -> (Rect, bool) {
    let bytes_h = h.max(0) as usize;
    let stride = (w.max(0) as usize) * 4;
    let alpha = |x: usize, y: usize| -> u8 {
        let at = y * stride + x * 4 + 3;
        *image.get(at).unwrap_or(&0)
    };
    let cols: Vec<usize> = (0..w.max(0) as usize)
        .map(|x| (0..bytes_h).filter(|y| alpha(x, *y) == 0).count())
        .collect();
    let (mut bx0, mut bx1, mut best, mut run, mut start) = (0, 0, 0, 0, 0);
    for (x, &count) in cols.iter().enumerate() {
        if count * 64 >= bytes_h * 63 {
            if run == 0 {
                start = x;
            }
            run += 1;
            if run > best {
                best = run;
                bx0 = start;
                bx1 = x;
            }
        } else {
            run = 0;
        }
    }
    let mut hole = Rect::default();
    let mut overlay = false;
    if best > 0 {
        let span = bx1 - bx0 + 1;
        let (mut y0, mut y1, mut rbest, mut rrun, mut rstart) = (0, 0, 0, 0, 0);
        for y in 0..bytes_h {
            let n = (bx0..=bx1).filter(|x| alpha(*x, y) == 0).count();
            if n * 64 >= span * 63 {
                if rrun == 0 {
                    rstart = y;
                }
                rrun += 1;
                if rrun > rbest {
                    rbest = rrun;
                    y0 = rstart;
                    y1 = y;
                }
            } else {
                rrun = 0;
            }
        }
        if y1 >= y0 {
            hole = Rect {
                x: bx0 as f32,
                y: y0 as f32,
                w: (bx1 - bx0 + 1) as f32,
                h: (y1 - y0 + 1) as f32,
            };
            let center = alpha(bx0 + (hole.w as usize) / 2, y0 + (hole.h as usize) / 2);
            overlay = center < 8;
        }
    }
    if hole.w <= 0.0 || hole.h <= 0.0 {
        hole = Rect {
            x: 0.0,
            y: 0.0,
            w: w as f32,
            h: h as f32,
        };
        overlay = false;
        log(&format!(
            "platform: bezel {path} {w}x{h}: no transparent screen hole"
        ));
    }
    log(&format!(
        "platform: bezel {path} {w}x{h} hole {},{}-{},{} ({}x{}) {}",
        hole.x as i32,
        hole.y as i32,
        (hole.x + hole.w) as i32 - 1,
        (hole.y + hole.h) as i32 - 1,
        hole.w as i32,
        hole.h as i32,
        if overlay { "overlay" } else { "underlay" }
    ));
    (hole, overlay)
}

fn layout(state: &mut State, win_w: i32, win_h: i32, fw: i32, fh: i32) {
    if state.bezel_rgba.is_none() {
        state.bezel_dst = Rect {
            x: 0.0,
            y: 0.0,
            w: win_w as f32,
            h: win_h as f32,
        };
        state.game_dst = state.bezel_dst;
        return;
    }
    let scale = (win_w as f32 / state.bezel_w as f32).min(win_h as f32 / state.bezel_h as f32);
    state.bezel_dst = Rect {
        x: (win_w as f32 - state.bezel_w as f32 * scale) * 0.5,
        y: (win_h as f32 - state.bezel_h as f32 * scale) * 0.5,
        w: state.bezel_w as f32 * scale,
        h: state.bezel_h as f32 * scale,
    };
    let hole = Rect {
        x: state.bezel_dst.x + state.hole.x * scale,
        y: state.bezel_dst.y + state.hole.y * scale,
        w: state.hole.w * scale,
        h: state.hole.h * scale,
    };
    if fw <= 0 || fh <= 0 {
        state.game_dst = hole;
        return;
    }
    let gs = (hole.w / fw as f32).min(hole.h / fh as f32);
    state.game_dst = Rect {
        x: hole.x + (hole.w - fw as f32 * gs) * 0.5,
        y: hole.y + (hole.h - fh as f32 * gs) * 0.5,
        w: fw as f32 * gs,
        h: fh as f32 * gs,
    };
}

fn dump_on_exit() {
    if let Some(path) = path_env("OTOMEDIUS_DUMP_FB") {
        abi::render_dump_fb(&format!("{path}.quit"));
    }
}

fn quit_game() {
    dump_on_exit();
    crate::movie::movie_close();
    std::process::exit(0);
}

fn pump_events(st: &mut State, timeout: Duration) {
    if st.headless {
        return;
    }
    let Some(mut el) = EVENT_LOOP.with(|cell| cell.borrow_mut().take()) else {
        return;
    };
    let status = el.pump_app_events(Some(timeout), &mut st.app);
    EVENT_LOOP.with(|cell| *cell.borrow_mut() = Some(el));
    if st.app.quit_requested || matches!(status, PumpStatus::Exit(_)) {
        log("platform: quit");
        quit_game();
    }
}

pub(crate) fn init() -> i32 {
    let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
    if st.ready {
        return 0;
    }
    let (mut win_w, mut win_h) = (1366, 768);
    if let Some(ws) = env("OTOMEDIUS_WINDOW_SIZE") {
        let parts: Vec<_> = ws.split('x').collect();
        if parts.len() == 2 {
            if let (Ok(w), Ok(h)) = (parts[0].parse::<i32>(), parts[1].parse::<i32>()) {
                if w >= 320 && h >= 180 {
                    win_w = w;
                    win_h = h;
                }
            }
        }
    }

    if is_headless() {
        st.headless = true;
        st.app.headless = true;
        st.ready = true;
        log(&format!("platform: headless pure-Rust mode ({win_w}x{win_h})"));
        return 0;
    }

    let Ok(el) = EventLoop::builder().build() else {
        eprintln!("platform: winit EventLoop creation failed, falling back to headless");
        st.headless = true;
        st.app.headless = true;
        st.ready = true;
        return 0;
    };

    st.app.init_win_w = win_w;
    st.app.init_win_h = win_h;
    st.app.fullscreen = !flag("OTOMEDIUS_WINDOWED") || flag("OTOMEDIUS_FULLSCREEN");
    EVENT_LOOP.with(|cell| *cell.borrow_mut() = Some(el));

    for _ in 0..8 {
        pump_events(&mut st, Duration::from_millis(10));
        if st.app.window.is_some() {
            break;
        }
    }

    if let Some(bez_path) = bezel_choose() {
        if let Some((bw, bh, rgba)) = load_bezel_png(&bez_path) {
            let (hole, overlay) = bezel_open(&bez_path, bw as i32, bh as i32, &rgba);
            st.hole = hole;
            st.overlay = overlay;
            st.bezel_w = bw as i32;
            st.bezel_h = bh as i32;
            if let Some(ref mut gpu) = st.app.gpu {
                let quad = gpu.make_quad(bw, bh, wgpu::TextureFormat::Rgba8Unorm);
                Gpu::upload_quad(&quad, &gpu.queue, &rgba);
                gpu.bezel = Some(quad);
            }
            st.bezel_rgba = Some((bw, bh, rgba));
        }
    }

    let adapter = st
        .app
        .gpu
        .as_ref()
        .map(|g| g.adapter_name.as_str())
        .unwrap_or("none");
    log(&format!(
        "platform: winit/Wayland + wgpu ({adapter}) window {win_w}x{win_h}"
    ));
    st.ready = true;
    0
}

pub(crate) fn shutdown() {
    let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
    if !st.ready {
        return;
    }
    audio_close();
    st.app.gpu = None;
    st.app.window = None;
    EVENT_LOOP.with(|cell| *cell.borrow_mut() = None);
    st.ready = false;
}

pub(crate) fn set_size(w: i32, h: i32) {
    let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
    if w > 0 && h > 0 {
        st.w = w;
        st.h = h;
        st.app.game_w = w;
        st.app.game_h = h;
        if !st.headless && st.bezel_rgba.is_none() {
            if let Some(ref win) = st.app.window {
                let _ = win.request_inner_size(LogicalSize::new(w, h));
            }
        }
    }
}

pub(crate) fn clear(flags: u32, color: u32) {
    if flags & 1 != 0 {
        state().lock().unwrap_or_else(|e| e.into_inner()).clear =
            0xFF00_0000 | (color & 0x00FF_FFFF);
    }
}

pub(crate) fn present() {
    let Some((fb, fw, fh)) = abi::framebuffer_ptr() else {
        let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
        if st.ready {
            pump_events(&mut st, Duration::ZERO);
        }
        return;
    };
    let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
    if !st.ready {
        return;
    }
    if st.headless {
        st.fb_w = fw as i32;
        st.fb_h = fh as i32;
        st.presents += 1;
        return;
    }

    let need_tex = st.app.gpu.as_ref().is_some_and(|g| g.game.is_none())
        || st.fb_w != fw as i32
        || st.fb_h != fh as i32;
    st.fb_w = fw as i32;
    st.fb_h = fh as i32;
    let (pw, ph) = (st.app.phys_w, st.app.phys_h);
    layout(&mut st, pw, ph, fw as i32, fh as i32);
    st.app.game_dst = st.game_dst;
    pump_events(&mut st, Duration::ZERO);

    let game_dst = st.game_dst;
    let bezel_dst = st.bezel_dst;
    let overlay = st.overlay;
    let clear = st.clear;
    if let Some(ref mut gpu) = st.app.gpu {
        if fw > 0 && fh > 0 {
            if need_tex {
                gpu.game = Some(gpu.make_quad(fw, fh, wgpu::TextureFormat::Bgra8Unorm));
            }
            if let Some(ref quad) = gpu.game {
                let slice = abi::host_slice(fb as *const u8, (fw * fh * 4) as usize);
                Gpu::upload_quad(quad, &gpu.queue, slice);
            }
        }
        gpu.render_frame(game_dst, bezel_dst, overlay, clear);
    }
    st.presents += 1;
}

pub(crate) fn wait() {
    let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
    if !st.ready {
        return;
    }
    if st.headless {
        return;
    }
    pump_events(&mut st, Duration::from_millis(1));
}

pub(crate) fn audio_open(rate: i32, channels: i32) -> i32 {
    if rate <= 0 || channels <= 0 {
        return -1;
    }
    let mut au = audio_state().lock().unwrap_or_else(|e| e.into_inner());
    if au.stream.is_some() && au.rate == rate && au.channels == channels {
        return 0;
    }
    au.stream = None;
    au.dump = None;
    au.rate = rate;
    au.channels = channels;
    if is_audio_dummy() {
        au.dummy = true;
        return 0;
    }
    let Ok(device) = PulseDevice::default_output() else {
        log("platform: PulseAudio/PipeWire unavailable, running audio muted");
        au.dummy = true;
        return 0;
    };
    let mut cfg = StreamConfig::stereo_48k();
    cfg.sample_rate = rate as u32;
    cfg.channels = channels.clamp(1, 2) as u16;
    match device.open_output_concrete(cfg) {
        Ok(stream) => {
            au.dummy = false;
            au.stream = Some(stream);
            log(&format!("platform: oxisound-pulse {rate} Hz {channels} ch"));
            0
        }
        Err(e) => {
            log(&format!("platform: oxisound-pulse stream failed: {e}"));
            au.dummy = true;
            0
        }
    }
}

pub(crate) fn audio_close() {
    let mut au = audio_state().lock().unwrap_or_else(|e| e.into_inner());
    au.dump = None;
    au.stream = None;
    au.rate = 0;
    au.channels = 0;
}

pub(crate) fn audio_write(data: &[u8]) {
    if data.is_empty() {
        return;
    }
    let mut au = audio_state().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(path) = path_env("OTOMEDIUS_AUDIO_STREAM_DUMP") {
        if au.dump.is_none() {
            au.dump = OpenOptions::new().create(true).append(true).open(&path).ok();
        }
        if let Some(file) = au.dump.as_mut() {
            let _ = file.write_all(data);
        }
    }
    if au.dummy {
        return;
    }
    let Some(stream) = au.stream.as_mut() else {
        return;
    };
    let mut samples = Vec::with_capacity(data.len() / 2);
    for pair in data.chunks_exact(2) {
        let s = i16::from_le_bytes([pair[0], pair[1]]);
        samples.push(s as f32 / 32768.0);
    }
    if stream.write(&samples).is_err() {
        au.dropped += 1;
        if au.dropped == 1 || au.dropped % 50 == 0 {
            eprintln!("audio: dropped {} chunk(s)", au.dropped);
        }
    }
}

pub(crate) fn read_pad(out: &mut PadState) {
    *out = PadState::default();
    let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
    if !st.ready {
        return;
    }
    let has = |codes: &[KeyCode]| codes.iter().any(|c| st.app.keys.contains(c));
    if has(&[KeyCode::ArrowUp, KeyCode::KeyW]) {
        out.up = 1;
    }
    if has(&[KeyCode::ArrowDown, KeyCode::KeyS]) {
        out.down = 1;
    }
    if has(&[KeyCode::ArrowLeft, KeyCode::KeyA]) {
        out.left = 1;
    }
    if has(&[KeyCode::ArrowRight, KeyCode::KeyD]) {
        out.right = 1;
    }
    if has(&[KeyCode::KeyZ, KeyCode::KeyJ]) {
        out.b1 = 1;
    }
    if has(&[KeyCode::KeyX, KeyCode::KeyK]) {
        out.b2 = 1;
    }
    if has(&[KeyCode::KeyC, KeyCode::KeyL]) {
        out.b3 = 1;
    }
    if has(&[KeyCode::KeyV, KeyCode::KeyI]) {
        out.b4 = 1;
    }
    if has(&[KeyCode::Enter, KeyCode::NumpadEnter]) {
        out.start = 1;
    }
    if has(&[KeyCode::Digit5, KeyCode::Digit6]) {
        out.coin = 1;
    }
    if st.app.keys.contains(&KeyCode::F1) {
        out.test = 1;
    }
    if st.app.keys.contains(&KeyCode::F2) {
        out.service = 1;
    }
    if st.app.keys.contains(&KeyCode::F3) {
        out.coinmech = 1;
    }

    st.joysticks.poll();
    let j = &st.joysticks;
    if j.axes[1] < -8000 || j.axes[7] < -8000 {
        out.up = 1;
    }
    if j.axes[1] > 8000 || j.axes[7] > 8000 {
        out.down = 1;
    }
    if j.axes[0] < -8000 || j.axes[6] < -8000 {
        out.left = 1;
    }
    if j.axes[0] > 8000 || j.axes[6] > 8000 {
        out.right = 1;
    }
    if j.btn(0) {
        out.b1 = 1;
    }
    if j.btn(1) {
        out.b2 = 1;
    }
    if j.btn(2) {
        out.b3 = 1;
    }
    if j.btn(3) {
        out.b4 = 1;
    }
    if j.btn(6) {
        out.coin = 1;
    }
    if j.btn(7) {
        out.start = 1;
    }
}

pub(crate) fn read_touch(out: &mut TouchState) {
    *out = TouchState::default();
    let st = state().lock().unwrap_or_else(|e| e.into_inner());
    if !st.ready {
        return;
    }
    out.x = st.app.touch_x.clamp(0.0, 1.0);
    out.y = st.app.touch_y.clamp(0.0, 1.0);
    out.pressed = st.app.touch_pressed;
    out.pressure = st.app.touch_pressure;
}
