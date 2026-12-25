//! What the computer has: memory, chip, graphics card, free disk and build tools.
//!
//! Read with the system's own tools (`sysctl`, `/proc`, `nvidia-smi`, `df`), each with a short
//! time limit, and on Windows from its own APIs (no PowerShell: it was slow to start, often past
//! the time limit, and opened windows); whatever cannot be read is left out, never guessed as
//! more.

use i18n::tr;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use platform::NoWindow as _;

const GB: f64 = 1e9;
/// Memory is sold in binary gigabytes: a "16 GB" Mac has 16 × 2³⁰ bytes, 17.2 × 10⁹.
const MEMORY_GB: f64 = 1_073_741_824.;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Os {
    Macos,
    Linux,
    Windows,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppleTier {
    Base,
    Pro,
    Max,
    Ultra,
}

/// An Apple chip, like the M3 Pro.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppleChip {
    pub generation: u32,
    pub tier: AppleTier,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Vendor {
    Nvidia,
    Amd,
    Intel,
}

/// Graphics that models can run on: a card with memory of its own, or graphics that share the
/// system's memory and are fast enough to be worth it (DGX Spark's GB10, AMD's Ryzen AI chips).
#[derive(Debug, Clone, PartialEq)]
pub struct Gpu {
    pub name: String,
    pub vendor: Vendor,
    /// Bytes of memory the graphics may use: the card's own, or for shared memory what the
    /// system lets the graphics have.
    pub vram: u64,
    /// The memory is the system's (`vram` is the share the graphics may use).
    pub unified: bool,
    /// The NVIDIA driver's major version, like 580: which CUDA builds run.
    pub driver: Option<u32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Hardware {
    pub os: Os,
    pub arm64: bool,
    /// Like `(26, 4)`.
    pub os_version: Option<(u32, u32)>,
    pub cpu: String,
    pub apple: Option<AppleChip>,
    /// Graphics cores of an Apple chip: the cut-down variants of a Max have less bandwidth.
    pub gpu_cores: Option<u32>,
    /// Bytes of memory.
    pub ram: u64,
    pub gpu: Option<Gpu>,
    pub avx512: bool,
    /// Bytes free where models are kept.
    pub free_disk: Option<u64>,
    /// The build tools found on the `PATH` (`cmake`, `c++`, `swift`).
    pub tools: Vec<String>,
}

/// One thing [`Hardware::facts`] tells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fact {
    Chip,
    Memory,
    Graphics,
    /// How much memory a model may take here.
    ForModels,
    Disk,
    System,
    /// Build tools, which engines built from source need.
    Tools,
}

impl Fact {
    pub fn label(self) -> &'static str {
        match self {
            Self::Chip => tr!("Processor"),
            Self::Memory => tr!("Memory"),
            Self::Graphics => tr!("Graphics"),
            Self::ForModels => tr!("For models"),
            Self::Disk => tr!("Disk"),
            Self::System => tr!("System"),
            Self::Tools => tr!("Build tools"),
        }
    }
}

/// Where the model's weights live while it runs, which decides the speed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Accel {
    /// Apple's unified memory.
    Metal,
    Cuda,
    Vulkan,
    Cpu,
}

impl Accel {
    pub fn key(self) -> &'static str {
        match self {
            Self::Metal => "metal",
            Self::Cuda => "cuda",
            Self::Vulkan => "vulkan",
            Self::Cpu => "cpu",
        }
    }
}

impl Hardware {
    /// The platforms engines are built for that fit this computer, best first, like
    /// `["linux-x64-cuda", "linux-x64-vulkan", "linux-x64-cpu"]`.
    pub fn platforms(&self) -> Vec<(String, Accel)> {
        let os = match self.os {
            Os::Macos => "macos",
            Os::Linux => "linux",
            Os::Windows => "windows",
        };
        let arch = if self.arm64 { "arm64" } else { "x64" };
        let accels: &[Accel] = match (self.os, &self.gpu) {
            (Os::Macos, _) if self.arm64 => &[Accel::Metal],
            // Intel Macs: llama.cpp's build for them runs on the processor (their graphics are
            // too small or too old to help).
            (Os::Macos, _) => &[Accel::Cpu],
            (_, Some(gpu)) if gpu.vendor == Vendor::Nvidia && self.cuda_runs(gpu) => {
                &[Accel::Cuda, Accel::Vulkan, Accel::Cpu]
            }
            (_, Some(_)) => &[Accel::Vulkan, Accel::Cpu],
            _ => &[Accel::Cpu],
        };
        accels
            .iter()
            .map(|accel| (format!("{os}-{arch}-{}", accel.key()), *accel))
            .collect()
    }

    /// Whether the CUDA builds run on this NVIDIA driver: CUDA 12 builds (x64) from driver 525,
    /// CUDA 13 builds (ARM) from 580. An unknown driver gets Vulkan, which any driver runs.
    fn cuda_runs(&self, gpu: &Gpu) -> bool {
        let needs = if self.arm64 { 580 } else { 525 };
        gpu.driver.is_some_and(|driver| driver >= needs)
    }

    /// Bytes a model may take while running with `accel`, leaving room for the system and apps.
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )]
    pub fn budget(&self, accel: Accel) -> u64 {
        let share = |bytes: u64, share: f64| (bytes as f64 * share) as u64;
        match (accel, &self.gpu) {
            // macOS lets the graphics side use about three quarters of the memory.
            (Accel::Metal, _) => share(self.ram, 0.70),
            // Shared memory: what the graphics may have, and room for the system.
            (Accel::Cuda | Accel::Vulkan, Some(gpu)) if gpu.unified => {
                share(gpu.vram.min(self.ram), 0.90).min(share(self.ram, 0.75))
            }
            (Accel::Cuda | Accel::Vulkan, Some(gpu)) => share(gpu.vram, 0.90),
            _ => share(self.ram, 0.60),
        }
    }

    /// Memory bandwidth in GB/s where the weights are read from with `accel`: what decoding speed
    /// mostly depends on. Typical values for the chip or card, else a conservative guess.
    pub fn bandwidth(&self, accel: Accel) -> f64 {
        match (accel, &self.gpu, self.apple) {
            (Accel::Metal, _, Some(chip)) => apple_bandwidth_with(chip, self.gpu_cores),
            (Accel::Cuda | Accel::Vulkan, Some(gpu), _) => gpu_bandwidth(gpu),
            _ => cpu_bandwidth(&self.cpu, self.os, self.arm64),
        }
    }

    /// Bytes of the system's memory a model may take beside a graphics card, for the part of
    /// it that does not fit on the card (llama.cpp keeps it there, a mixture of experts' experts first).
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )]
    pub fn beside_card(&self) -> u64 {
        match &self.gpu {
            Some(gpu) if !gpu.unified => (self.ram as f64 * 0.50) as u64,
            _ => 0,
        }
    }

    /// `M3 Pro · 18 GB memory · macOS 27.0`.
    #[allow(clippy::cast_precision_loss)]
    pub fn summary(&self) -> String {
        let mut parts: Vec<String> = match self.apple {
            Some(chip) => vec![chip.label()],
            None if self.cpu.is_empty() => vec![],
            None => vec![self.cpu.clone()],
        };
        let memory = if self.apple.is_some() {
            tr!("unified memory")
        } else {
            "memory"
        };
        parts.push(tr!("{:.0} GB {memory}", self.ram as f64 / MEMORY_GB));
        if let Some(gpu) = &self.gpu {
            parts.push(tr!("{} ({:.0} GB)", gpu.name, gpu.vram as f64 / MEMORY_GB));
        }
        let os = match self.os {
            Os::Macos => "macOS",
            Os::Linux => "Linux",
            Os::Windows => "Windows",
        };
        parts.push(match self.os_version {
            Some((major, minor)) if self.os == Os::Macos => format!("{os} {major}.{minor}"),
            _ => os.to_owned(),
        });
        parts.join(" · ")
    }

    /// What was found, one fact a line, for people.
    #[allow(clippy::cast_precision_loss)]
    pub fn facts(&self) -> Vec<(Fact, String)> {
        let gb = |bytes: u64| format!("{:.0} GB", bytes as f64 / GB);
        let memory_gb = |bytes: u64| format!("{:.0} GB", bytes as f64 / MEMORY_GB);
        let chip = match self.apple {
            Some(chip) => chip.label(),
            None if self.cpu.is_empty() => tr!("Unknown").to_owned(),
            None => self.cpu.clone(),
        };
        let memory = if self.apple.is_some() {
            tr!("{} unified memory", memory_gb(self.ram))
        } else {
            memory_gb(self.ram)
        };
        let graphics = match (self.apple, &self.gpu) {
            (Some(chip), _) if self.os == Os::Macos => tr!(
                "{} GPU with Metal · ~{:.0} GB/s",
                chip.label(),
                apple_bandwidth(chip)
            ),
            (_, Some(gpu)) => tr!(
                "{} · {} · ~{:.0} GB/s",
                gpu.name,
                memory_gb(gpu.vram),
                gpu_bandwidth(gpu)
            ),
            _ => tr!("None that models can use: they run on the processor").to_owned(),
        };
        let for_models = self.platforms().first().map_or_else(
            || tr!("Unknown").to_owned(),
            |(_, accel)| tr!("Up to about {} for a model", gb(self.budget(*accel))),
        );
        let os = match self.os {
            Os::Macos => "macOS",
            Os::Linux => "Linux",
            Os::Windows => "Windows",
        };
        let os = match self.os_version {
            Some((major, minor)) if self.os == Os::Macos => format!("{os} {major}.{minor}"),
            _ => os.to_owned(),
        };
        let arch = if self.arm64 { "arm64" } else { "x86-64" };
        let tools = if self.tools.is_empty() {
            tr!("None found").to_owned()
        } else {
            self.tools.join(", ")
        };
        vec![
            (Fact::Chip, chip),
            (Fact::Memory, memory),
            (Fact::Graphics, graphics),
            (Fact::ForModels, for_models),
            (
                Fact::Disk,
                self.free_disk.map_or_else(
                    || tr!("Unknown").to_owned(),
                    |free| tr!("{} free", gb(free)),
                ),
            ),
            (Fact::System, format!("{os} · {arch}")),
            (Fact::Tools, tools),
        ]
    }

    /// Whether this macOS is at least `version` (`"26.4"`).
    pub fn macos_at_least(&self, version: &str) -> bool {
        let wanted = parse_version(version);
        self.os == Os::Macos
            && matches!((self.os_version, wanted), (Some(have), Some(want)) if have >= want)
    }

    pub fn has_tool(&self, tool: &str) -> bool {
        self.tools.iter().any(|have| have == tool)
    }
}

impl AppleChip {
    pub fn label(self) -> String {
        let tier = match self.tier {
            AppleTier::Base => "",
            AppleTier::Pro => " Pro",
            AppleTier::Max => " Max",
            AppleTier::Ultra => " Ultra",
        };
        format!("Apple M{}{tier}", self.generation)
    }
}

/// Typical memory bandwidth of an Apple chip in GB/s (the cut-down variants of a Max have less).
pub fn apple_bandwidth(chip: AppleChip) -> f64 {
    use AppleTier::{Base, Max, Pro, Ultra};
    match (chip.generation, chip.tier) {
        (1, Base) => 68.,
        (2 | 3, Base) => 100.,
        (4, Base) => 120.,
        (3, Pro) => 150.,
        (1 | 2, Pro) => 200.,
        (4, Pro) => 273.,
        (1..=3, Max) => 400.,
        (4, Max) => 546.,
        (_, Ultra) => 800.,
        // M5 and later: the M5's own figure, and the same growth for the larger chips.
        (_, Base) => 153.,
        (_, Pro) => 300.,
        (_, Max) => 600.,
    }
}

/// [`apple_bandwidth`], knowing the graphics cores: the cut-down M3 Max (30 cores) and M4 Max
/// (32 cores) have narrower memory.
pub fn apple_bandwidth_with(chip: AppleChip, gpu_cores: Option<u32>) -> f64 {
    match (chip.generation, chip.tier, gpu_cores) {
        (3, AppleTier::Max, Some(cores)) if cores <= 30 => 300.,
        (4, AppleTier::Max, Some(cores)) if cores <= 32 => 410.,
        _ => apple_bandwidth(chip),
    }
}

/// Typical memory bandwidth of the processor's memory in GB/s, from its name: chips with wide
/// LPDDR5X memory are much faster than two channels of DDR5.
pub fn cpu_bandwidth(cpu: &str, os: Os, arm64: bool) -> f64 {
    let name = cpu.to_lowercase();
    if name.contains("ryzen ai max") {
        256.
    } else if name.contains("snapdragon") || name.contains("x elite") || name.contains("x plus") {
        135.
    } else if name.contains("ryzen ai")
        || (name.contains("ultra") && name.trim_end().ends_with('v'))
    {
        // Strix Point and Lunar Lake: LPDDR5X on a 128-bit bus.
        120.
    } else if !arm64 && os == Os::Macos {
        // Intel Macs: two channels of DDR4 (LPDDR3 in the older laptops).
        40.
    } else if arm64 && os == Os::Linux {
        // Single-board computers (a Raspberry Pi 5 has about 17 GB/s); servers are faster but
        // rarely run this.
        25.
    } else {
        // Two channels of DDR5 in practice.
        70.
    }
}

/// Typical memory bandwidth of a graphics card in GB/s, from its name, else from its memory.
#[allow(clippy::cast_precision_loss)]
pub fn gpu_bandwidth(gpu: &Gpu) -> f64 {
    let name = gpu.name.to_lowercase();
    let laptop = name.contains("laptop") || name.contains("mobile") || name.contains("max-q");
    let known: &[(&str, f64, f64)] = &[
        // (model, desktop, laptop)
        // Shared memory: DGX Spark, AMD Strix Halo and Strix Point, Phoenix.
        ("gb10", 273., 273.),
        ("8060s", 256., 256.),
        ("8050s", 256., 256.),
        ("8040s", 256., 256.),
        ("890m", 120., 120.),
        ("880m", 120., 120.),
        ("780m", 90., 90.),
        ("760m", 90., 90.),
        ("rx 9070", 640., 640.),
        ("rx 9060 xt", 320., 320.),
        ("7900 xtx", 960., 960.),
        ("7900 xt", 800., 800.),
        ("7900 gre", 576., 576.),
        ("7800 xt", 624., 624.),
        ("7700 xt", 432., 432.),
        ("7600", 288., 288.),
        ("6900 xt", 512., 512.),
        ("6800", 512., 512.),
        ("b580", 456., 456.),
        ("b570", 380., 380.),
        ("a770", 560., 560.),
        ("a750", 512., 512.),
        ("5090", 1792., 896.),
        ("5080", 960., 896.),
        ("5070 ti", 896., 448.),
        ("5070", 672., 384.),
        ("5060 ti", 448., 448.),
        ("5060", 448., 384.),
        ("4090", 1008., 576.),
        ("4080", 717., 432.),
        ("4070 ti", 504., 432.),
        ("4070", 504., 256.),
        ("4060 ti", 288., 288.),
        ("4060", 272., 256.),
        ("4050", 192., 192.),
        ("3090", 936., 936.),
        ("3080", 760., 448.),
        ("3070", 448., 448.),
        ("3060", 360., 336.),
        ("2080 ti", 616., 616.),
        ("2080", 448., 448.),
        ("2070", 448., 448.),
        ("2060", 336., 336.),
    ];
    if let Some((_, desktop, mobile)) = known.iter().find(|(model, ..)| name.contains(model)) {
        return if laptop { *mobile } else { *desktop };
    }
    match gpu.vram as f64 / GB {
        v if v <= 8.5 => 256.,
        v if v <= 12.5 => 360.,
        v if v <= 16.5 => 448.,
        _ => 700.,
    }
}

/// Looks at this computer. `models_dir` is where models would go (for the free space), `path`
/// the `PATH` builds would run with (the login shell's). Blocks for up to a few seconds.
pub fn scan(models_dir: &Path, path: Option<&OsStr>) -> Hardware {
    let os = if cfg!(target_os = "macos") {
        Os::Macos
    } else if cfg!(target_os = "windows") {
        Os::Windows
    } else {
        Os::Linux
    };
    let arm64 = cfg!(target_arch = "aarch64");
    let mut hardware = Hardware {
        os,
        arm64,
        os_version: None,
        cpu: String::new(),
        apple: None,
        gpu_cores: None,
        ram: 0,
        gpu: None,
        avx512: false,
        free_disk: None,
        tools: ["cmake", "c++", "swift"]
            .into_iter()
            .filter(|tool| on_path(tool, path))
            .map(str::to_owned)
            .collect(),
    };
    match os {
        Os::Macos => {
            hardware.cpu =
                output("sysctl", &["-n", "machdep.cpu.brand_string"]).unwrap_or_default();
            hardware.apple = parse_apple_chip(&hardware.cpu);
            hardware.ram = output("sysctl", &["-n", "hw.memsize"])
                .and_then(|text| text.parse().ok())
                .unwrap_or_default();
            hardware.os_version = output("sw_vers", &["-productVersion"])
                .as_deref()
                .and_then(parse_version);
            hardware.gpu_cores = output("ioreg", &["-rc", "AGXAccelerator", "-d1"])
                .as_deref()
                .and_then(parse_gpu_cores);
        }
        Os::Linux => {
            let cpuinfo = std::fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
            hardware.cpu = parse_cpuinfo_name(&cpuinfo);
            hardware.avx512 = cpuinfo.contains(" avx512f");
            hardware.ram = std::fs::read_to_string("/proc/meminfo")
                .ok()
                .and_then(|text| parse_meminfo(&text))
                .unwrap_or_default();
            hardware.gpu = nvidia_gpu(hardware.ram)
                .or_else(|| linux_gpu(Path::new("/sys/class/drm"), &hardware.cpu, hardware.ram));
        }
        Os::Windows => {
            #[cfg(windows)]
            {
                use platform::windows;
                hardware.cpu = windows::processor_name().unwrap_or_default();
                hardware.ram = windows::total_memory().unwrap_or_default();
                let adapters: Vec<_> = windows::graphics_adapters()
                    .into_iter()
                    .map(|a| (a.name, a.vendor_id, a.dedicated_memory))
                    .collect();
                // nvidia-smi knows an NVIDIA card's memory best; DirectX lists every card.
                hardware.gpu = nvidia_gpu(hardware.ram).or_else(|| pick_adapter(&adapters));
            }
        }
    }
    #[cfg(target_arch = "x86_64")]
    {
        hardware.avx512 |= std::arch::is_x86_feature_detected!("avx512f");
    }
    hardware.free_disk = free_space(models_dir);
    hardware
}

/// Memory a graphics card needs of its own to be worth running models on.
const MIN_VRAM: u64 = 2_000_000_000;

/// The card to run models on from Windows' list of graphics adapters (name, PCI vendor, bytes
/// of memory of its own): the one with the most memory, leaving out graphics built into the
/// processor (which use the system's memory, like the processor itself).
pub fn pick_adapter(adapters: &[(String, u32, u64)]) -> Option<Gpu> {
    adapters
        .iter()
        .filter(|(name, _, vram)| {
            *vram >= MIN_VRAM && (!is_integrated(name) || fast_integrated(name))
        })
        .filter_map(|(name, vendor, vram)| {
            let vendor = match vendor {
                0x10DE => Vendor::Nvidia,
                0x1002 | 0x1022 => Vendor::Amd,
                0x8086 => Vendor::Intel,
                _ => return None,
            };
            Some(Gpu {
                name: name.clone(),
                vendor,
                vram: *vram,
                unified: is_integrated(name),
                driver: None,
            })
        })
        .max_by_key(|gpu| gpu.vram)
}

/// Whether an adapter's name is that of graphics built into the processor ("AMD Radeon(TM)
/// Graphics", "AMD Radeon 780M Graphics", "Intel(R) UHD Graphics", "Intel(R) Arc(TM)
/// Graphics"), which may still report memory set aside for it.
pub fn is_integrated(name: &str) -> bool {
    let name = name.to_lowercase();
    let discrete_intel = name.contains("arc")
        && name.split_whitespace().any(|word| {
            let mut chars = word.chars();
            matches!(chars.next(), Some('a' | 'b'))
                && chars.as_str().len() == 3
                && chars.as_str().chars().all(|c| c.is_ascii_digit())
        });
    let discrete = name.contains("rx ")
        || name.contains("radeon pro")
        || name.contains("radeon vii")
        || name.contains("nvidia")
        || discrete_intel;
    !discrete && (name.contains("graphics") || name.contains("uhd") || name.contains("iris"))
}

/// Graphics built into AMD's Ryzen AI chips, fast enough to run models on (the memory set aside
/// for them is what they may use).
pub fn fast_integrated(name: &str) -> bool {
    let name = name.to_lowercase();
    ["8060s", "8050s", "8040s", "890m", "880m"]
        .iter()
        .any(|model| name.contains(model))
}

/// The NVIDIA card, from `nvidia-smi` (on WSL it is not on the `PATH`). `ram` is the system's
/// memory, which graphics that share it (GB10) may use.
fn nvidia_gpu(ram: u64) -> Option<Gpu> {
    let args = [
        "--query-gpu=name,memory.total,driver_version",
        "--format=csv,noheader,nounits",
    ];
    let text = output("nvidia-smi", &args).or_else(|| {
        cfg!(target_os = "linux")
            .then(|| output("/usr/lib/wsl/lib/nvidia-smi", &args))
            .flatten()
    })?;
    let mut gpu = parse_nvidia_smi(&text)?;
    if gpu.unified {
        gpu.vram = ram;
    }
    Some(gpu)
}

/// AMD graphics on Linux, from the kernel's `drm` folder: a card's own memory
/// (`mem_info_vram_total`), or for graphics in the processor the larger of the memory set aside
/// and what the driver may map from the system (`mem_info_gtt_total`). Intel's are left out: the
/// processor runs models about as fast.
pub fn linux_gpu(drm: &Path, cpu: &str, ram: u64) -> Option<Gpu> {
    let read = |path: PathBuf| std::fs::read_to_string(path).ok();
    let number = |path: PathBuf| read(path).and_then(|text| text.trim().parse::<u64>().ok());
    let mut found: Vec<Gpu> = Vec::new();
    for entry in std::fs::read_dir(drm).ok()?.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with("card") || name.contains('-') {
            continue;
        }
        let device = entry.path().join("device");
        if read(device.join("vendor")).as_deref().map(str::trim) != Some("0x1002") {
            continue;
        }
        let vram = number(device.join("mem_info_vram_total")).unwrap_or(0);
        let gtt = number(device.join("mem_info_gtt_total")).unwrap_or(0);
        let label = read(device.join("product_name"))
            .map(|text| text.trim().to_owned())
            .filter(|text| !text.is_empty());
        // Graphics in the processor: the processor's name says which ("w/ Radeon 8060S").
        let built_in = cpu.to_lowercase().contains("radeon") && vram < ram / 2;
        let gpu = if built_in {
            let graphics = cpu
                .split_once(" w/ ")
                .map_or("AMD Radeon graphics", |(_, graphics)| graphics.trim());
            if !fast_integrated(graphics) {
                continue;
            }
            Gpu {
                name: format!("AMD {graphics}"),
                vendor: Vendor::Amd,
                vram: vram.max(gtt).min(ram),
                unified: true,
                driver: None,
            }
        } else {
            if vram < MIN_VRAM {
                continue;
            }
            Gpu {
                name: label.unwrap_or_else(|| "AMD Radeon graphics card".to_owned()),
                vendor: Vendor::Amd,
                vram,
                unified: false,
                driver: None,
            }
        };
        found.push(gpu);
    }
    found.into_iter().max_by_key(|gpu| gpu.vram)
}

/// Free bytes on the disk `dir` is on (or would be on).
fn free_space(dir: &Path) -> Option<u64> {
    let existing = dir.ancestors().find(|path| path.exists())?;
    #[cfg(windows)]
    {
        platform::windows::free_disk(existing)
    }
    #[cfg(not(windows))]
    {
        let text = output("df", &["-k", &existing.to_string_lossy()])?;
        parse_df(&text)
    }
}

fn on_path(tool: &str, path: Option<&OsStr>) -> bool {
    let Some(path) = path
        .map(OsStr::to_owned)
        .or_else(|| std::env::var_os("PATH"))
    else {
        return false;
    };
    std::env::split_paths(&path).any(|dir| {
        let file = dir.join(tool);
        file.is_file() || (cfg!(windows) && file.with_extension("exe").is_file())
    })
}

/// What `program` prints, if it runs within a few seconds and succeeds.
fn output(program: &str, args: &[&str]) -> Option<String> {
    let mut child = Command::new(program)
        .no_window()
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(_)) | Err(_) => return None,
            Ok(None) if std::time::Instant::now() > deadline => {
                let _ = child.kill();
                return None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
        }
    }
    let mut text = String::new();
    std::io::Read::read_to_string(&mut child.stdout.take()?, &mut text).ok()?;
    Some(text.trim().to_owned())
}

/// `"Apple M3 Pro"` → M3 Pro.
pub fn parse_apple_chip(brand: &str) -> Option<AppleChip> {
    let rest = brand.trim().strip_prefix("Apple M")?;
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    let generation = digits.parse().ok()?;
    let tier = match rest[digits.len()..].trim() {
        "Pro" => AppleTier::Pro,
        "Max" => AppleTier::Max,
        "Ultra" => AppleTier::Ultra,
        _ => AppleTier::Base,
    };
    Some(AppleChip { generation, tier })
}

/// `"26.4.1"` → `(26, 4)`.
pub fn parse_version(text: &str) -> Option<(u32, u32)> {
    let mut parts = text.trim().split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().map_or(Some(0), |minor| minor.parse().ok())?;
    Some((major, minor))
}

/// Total memory in bytes from `/proc/meminfo`.
pub fn parse_meminfo(text: &str) -> Option<u64> {
    let line = text.lines().find(|line| line.starts_with("MemTotal:"))?;
    let kib: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
    Some(kib * 1024)
}

pub fn parse_cpuinfo_name(text: &str) -> String {
    text.lines()
        .find_map(|line| line.strip_prefix("model name"))
        .and_then(|rest| rest.split_once(':'))
        .map_or_else(String::new, |(_, name)| name.trim().to_owned())
}

/// The first card of `nvidia-smi --query-gpu=name,memory.total,driver_version
/// --format=csv,noheader,nounits`. Graphics that share the system's memory (DGX Spark's GB10)
/// report no memory of their own (`[N/A]`): they come back `unified`, with `vram` 0 for the
/// caller to fill in.
pub fn parse_nvidia_smi(text: &str) -> Option<Gpu> {
    let mut fields = text.lines().next()?.split(',').map(str::trim);
    let name = fields.next().filter(|name| !name.is_empty())?;
    let memory = fields.next()?;
    let driver = fields
        .next()
        .and_then(|version| version.split('.').next()?.parse().ok());
    let mib = memory.parse::<u64>().ok();
    let shared = memory.contains("N/A") || memory.contains("Not Supported");
    if mib.is_none() && !shared {
        return None;
    }
    Some(Gpu {
        name: name.to_owned(),
        vendor: Vendor::Nvidia,
        vram: mib.unwrap_or(0) * 1024 * 1024,
        unified: shared,
        driver,
    })
}

/// `"gpu-core-count" = 40` in `ioreg -rc AGXAccelerator -d1`.
pub fn parse_gpu_cores(text: &str) -> Option<u32> {
    let line = text
        .lines()
        .find(|line| line.contains("\"gpu-core-count\""))?;
    line.rsplit('=').next()?.trim().parse().ok()
}

/// Free bytes from `df -k`'s second line.
pub fn parse_df(text: &str) -> Option<u64> {
    let line = text.lines().nth(1)?;
    let kib: u64 = line.split_whitespace().nth(3)?.parse().ok()?;
    Some(kib * 1024)
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    #[allow(clippy::float_cmp)] // exact table values
    fn reads_apple_chips() {
        let chip = |generation, tier| Some(AppleChip { generation, tier });
        assert_eq!(parse_apple_chip("Apple M3 Pro"), chip(3, AppleTier::Pro));
        assert_eq!(parse_apple_chip("Apple M4"), chip(4, AppleTier::Base));
        assert_eq!(
            parse_apple_chip("Apple M2 Ultra"),
            chip(2, AppleTier::Ultra)
        );
        assert_eq!(parse_apple_chip("Intel(R) Core(TM) i7"), None);
        assert_eq!(
            apple_bandwidth(AppleChip {
                generation: 4,
                tier: AppleTier::Pro
            }),
            273.
        );
        assert_eq!(
            apple_bandwidth(AppleChip {
                generation: 9,
                tier: AppleTier::Base
            }),
            153.
        );
    }

    #[test]
    #[allow(clippy::float_cmp)] // exact table values
    fn reads_system_tools() {
        assert_eq!(parse_version("26.4.1"), Some((26, 4)));
        assert_eq!(parse_version("27"), Some((27, 0)));
        assert_eq!(
            parse_meminfo("MemTotal:       16303536 kB\nMemFree: 1 kB"),
            Some(16_694_820_864)
        );
        assert_eq!(
            parse_cpuinfo_name("processor\t: 0\nmodel name\t: AMD Ryzen 7 7840U\n"),
            "AMD Ryzen 7 7840U"
        );
        let gpu = parse_nvidia_smi("NVIDIA GeForce RTX 4060 Laptop GPU, 8188, 581.42\n").unwrap();
        assert_eq!(
            (gpu.vram, gpu.driver, gpu.unified),
            (8188 * 1024 * 1024, Some(581), false)
        );
        assert_eq!(gpu_bandwidth(&gpu), 256.);
        // DGX Spark: memory shared with the system.
        let spark = parse_nvidia_smi("NVIDIA GB10, [N/A], 580.95.05\n").unwrap();
        assert_eq!(
            (spark.vram, spark.driver, spark.unified),
            (0, Some(580), true)
        );
        assert_eq!(gpu_bandwidth(&spark), 273.);
        assert_eq!(parse_nvidia_smi("NVIDIA X, [Unknown Error]"), None);
        assert_eq!(
            parse_gpu_cores("+-o AGXAcceleratorG14X\n    \"gpu-core-count\" = 16\n"),
            Some(16)
        );
        let df = "Filesystem 1024-blocks Used Available Capacity Mounted on\n/dev/disk3s5 971350180 500000000 400000000 56% /";
        assert_eq!(parse_df(df), Some(409_600_000_000));
    }

    #[test]
    fn picks_a_windows_graphics_card() {
        let gb = 1_000_000_000;
        let adapters = |list: &[(&str, u32, u64)]| -> Vec<(String, u32, u64)> {
            list.iter()
                .map(|(name, vendor, vram)| ((*name).to_owned(), *vendor, *vram))
                .collect()
        };
        let laptop = adapters(&[
            ("AMD Radeon(TM) Graphics", 0x1002, 2 * gb),
            ("NVIDIA GeForce RTX 4060 Laptop GPU", 0x10DE, 8 * gb),
        ]);
        let gpu = pick_adapter(&laptop).unwrap();
        assert_eq!((gpu.vendor, gpu.vram), (Vendor::Nvidia, 8 * gb));
        let desktop = adapters(&[("AMD Radeon RX 7800 XT", 0x1002, 16 * gb)]);
        assert_eq!(pick_adapter(&desktop).unwrap().vendor, Vendor::Amd);
        let arc = adapters(&[("Intel(R) Arc(TM) B580 Graphics", 0x8086, 12 * gb)]);
        assert_eq!(pick_adapter(&arc).unwrap().vendor, Vendor::Intel);
        // Graphics in the processor use the system's memory: the processor runs the model.
        let thin = adapters(&[
            ("AMD Radeon 780M Graphics", 0x1002, 4 * gb),
            ("Intel(R) UHD Graphics 620", 0x8086, gb / 8),
            ("Intel(R) Arc(TM) Graphics", 0x8086, 2 * gb),
            ("Microsoft Basic Render Driver", 0x1414, 0),
        ]);
        assert_eq!(pick_adapter(&thin), None);
        // Strix Halo's graphics, with memory set aside for them, are worth running on.
        let halo = adapters(&[("AMD Radeon(TM) 8060S Graphics", 0x1002, 64 * gb)]);
        let gpu = pick_adapter(&halo).unwrap();
        assert!(gpu.unified && gpu.vram == 64 * gb);
        assert!((gpu_bandwidth(&gpu) - 256.).abs() < 1e-9);
    }

    /// AMD graphics on Linux: a card, and Strix Halo's graphics sharing the memory.
    #[test]
    fn finds_amd_graphics_on_linux() {
        let gb: u64 = 1 << 30;
        let drm = tempfile::tempdir().unwrap();
        let card = |name: &str, vendor: &str, vram: u64, gtt: u64| {
            let device = drm.path().join(name).join("device");
            std::fs::create_dir_all(&device).unwrap();
            std::fs::write(device.join("vendor"), format!("{vendor}\n")).unwrap();
            std::fs::write(device.join("mem_info_vram_total"), vram.to_string()).unwrap();
            std::fs::write(device.join("mem_info_gtt_total"), gtt.to_string()).unwrap();
        };
        card("card0", "0x8086", 0, 0);
        card("card1", "0x1002", gb / 2, 96 * gb);
        let halo_cpu = "AMD RYZEN AI MAX+ 395 w/ Radeon 8060S";
        let gpu = linux_gpu(drm.path(), halo_cpu, 128 * gb).unwrap();
        assert_eq!(gpu.name, "AMD Radeon 8060S");
        assert!(gpu.unified && gpu.vram == 96 * gb);
        // A slow built-in one is left to the processor.
        assert_eq!(
            linux_gpu(
                drm.path(),
                "AMD Ryzen 7 7735U with Radeon Graphics",
                16 * gb
            ),
            None
        );
        card("card2", "0x1002", 16 * gb, 8 * gb);
        let gpu = linux_gpu(drm.path(), "AMD Ryzen 9 7950X", 64 * gb).unwrap();
        assert!(!gpu.unified && gpu.vram == 16 * gb);
    }

    #[test]
    fn picks_platforms_and_budgets() {
        let mac = Hardware {
            os: Os::Macos,
            arm64: true,
            os_version: Some((26, 4)),
            cpu: "Apple M3 Pro".into(),
            apple: parse_apple_chip("Apple M3 Pro"),
            gpu_cores: None,
            ram: 18 << 30,
            gpu: None,
            avx512: false,
            free_disk: None,
            tools: vec![],
        };
        assert_eq!(
            mac.platforms(),
            vec![("macos-arm64-metal".to_owned(), Accel::Metal)]
        );
        assert_eq!(mac.budget(Accel::Metal), 13_529_146_982);
        assert!(mac.macos_at_least("26.4") && !mac.macos_at_least("26.5"));
        assert_eq!(
            mac.summary(),
            "Apple M3 Pro · 18 GB unified memory · macOS 26.4"
        );
        let facts = Hardware {
            free_disk: Some(312_000_000_000),
            tools: vec!["cmake".into(), "swift".into()],
            ..mac.clone()
        }
        .facts();
        assert_eq!(
            facts,
            [
                (Fact::Chip, "Apple M3 Pro".to_owned()),
                (Fact::Memory, "18 GB unified memory".to_owned()),
                (
                    Fact::Graphics,
                    "Apple M3 Pro GPU with Metal · ~150 GB/s".to_owned()
                ),
                (Fact::ForModels, "Up to about 14 GB for a model".to_owned()),
                (Fact::Disk, "312 GB free".to_owned()),
                (Fact::System, "macOS 26.4 · arm64".to_owned()),
                (Fact::Tools, "cmake, swift".to_owned()),
            ]
        );
        let pc = Hardware {
            os: Os::Linux,
            arm64: false,
            gpu: parse_nvidia_smi("NVIDIA GeForce RTX 4060 Laptop GPU, 8188, 560.35"),
            apple: None,
            ..mac.clone()
        };
        let keys = |hardware: &Hardware| -> Vec<String> {
            hardware
                .platforms()
                .into_iter()
                .map(|(key, _)| key)
                .collect()
        };
        assert_eq!(
            keys(&pc),
            ["linux-x64-cuda", "linux-x64-vulkan", "linux-x64-cpu"]
        );
        // A driver too old for CUDA 12, or none known: Vulkan.
        let old = Hardware {
            gpu: parse_nvidia_smi("NVIDIA GeForce GTX 1080, 8192, 470.10"),
            ..pc.clone()
        };
        assert_eq!(keys(&old), ["linux-x64-vulkan", "linux-x64-cpu"]);
        // DGX Spark: CUDA 13 on ARM, with most of the shared memory for the model.
        let mut gb10 = parse_nvidia_smi("NVIDIA GB10, [N/A], 580.95.05").unwrap();
        gb10.vram = 128 << 30;
        let spark = Hardware {
            arm64: true,
            ram: 128 << 30,
            gpu: Some(gb10),
            ..pc.clone()
        };
        assert_eq!(
            keys(&spark),
            ["linux-arm64-cuda", "linux-arm64-vulkan", "linux-arm64-cpu"]
        );
        assert_eq!(spark.budget(Accel::Cuda), (128u64 << 30) * 3 / 4);
        assert_eq!(spark.beside_card(), 0);
        // Intel Macs and Windows on ARM run on the processor.
        let intel_mac = Hardware {
            arm64: false,
            cpu: "Intel(R) Core(TM) i7-9750H CPU @ 2.60GHz".into(),
            apple: None,
            ..mac.clone()
        };
        assert_eq!(keys(&intel_mac), ["macos-x64-cpu"]);
        assert!((intel_mac.bandwidth(Accel::Cpu) - 40.).abs() < 1e-9);
        let snapdragon = Hardware {
            os: Os::Windows,
            cpu: "Snapdragon(R) X Elite - X1E78100 - Qualcomm(R) Oryon(TM) CPU".into(),
            apple: None,
            ..mac.clone()
        };
        assert_eq!(keys(&snapdragon), ["windows-arm64-cpu"]);
        assert!((snapdragon.bandwidth(Accel::Cpu) - 135.).abs() < 1e-9);
        // A cut-down M4 Max has narrower memory.
        let binned = Hardware {
            apple: parse_apple_chip("Apple M4 Max"),
            gpu_cores: Some(32),
            ..mac
        };
        assert!((binned.bandwidth(Accel::Metal) - 410.).abs() < 1e-9);
    }
}
