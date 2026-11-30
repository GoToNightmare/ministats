//! What the meter measures: one module per section, each with its system-wide reading and
//! what its popup shows. Nothing in here knows about the menu bar or about how numbers are
//! written out; that is the job of [`crate::view`].

pub mod cpu;
pub mod disk;
pub mod gpu;
pub mod memory;
pub mod network;
mod processes;
mod rates;
mod temperature;

use std::str::FromStr;

pub use self::temperature::Temperature;

/// The sections of the meter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Cpu,
    Gpu,
    Memory,
    Disk,
    Network,
}

impl Kind {
    /// Every section, in menu bar order from left to right.
    pub const ALL: [Kind; 5] = [
        Kind::Network,
        Kind::Disk,
        Kind::Memory,
        Kind::Gpu,
        Kind::Cpu,
    ];
}

/// The name was not one of the sections.
#[derive(Debug, PartialEq, Eq)]
pub struct UnknownKind;

impl FromStr for Kind {
    type Err = UnknownKind;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        match name {
            "cpu" => Ok(Kind::Cpu),
            "gpu" => Ok(Kind::Gpu),
            "memory" | "ram" => Ok(Kind::Memory),
            "disk" | "ssd" => Ok(Kind::Disk),
            "network" | "net" => Ok(Kind::Network),
            _ => Err(UnknownKind),
        }
    }
}

/// Bytes per second in two directions: received and sent for network, read and written for
/// disk.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Throughput {
    pub inbound: f64,
    pub outbound: f64,
}

impl Throughput {
    pub fn total(self) -> f64 {
        self.inbound + self.outbound
    }
}

/// One set of system-wide readings. A `None` means the system did not give that reading this
/// time; for CPU and network that includes the moment before a second sample exists.
#[derive(Clone, Copy, Debug, Default)]
pub struct Reading {
    /// Percent of all cores busy since the previous sample.
    pub cpu: Option<f32>,
    /// Percent GPU utilisation right now.
    pub gpu: Option<f32>,
    pub memory: Option<memory::MemoryUse>,
    pub disk: Option<disk::DiskSpace>,
    pub network: Option<Throughput>,
}

/// Takes the system-wide readings. Holds what each section needs between samples.
pub struct Sampler {
    cpu: cpu::CpuMeter,
    gpu: gpu::GpuMeter,
    memory: memory::MemoryMeter,
    disk: disk::DiskMeter,
    network: network::NetworkMeter,
}

impl Sampler {
    /// Also records the baseline for the CPU and network rates, so the first rates are
    /// available one sample later.
    pub fn new() -> Self {
        Sampler {
            cpu: cpu::CpuMeter::new(),
            gpu: gpu::GpuMeter::new(),
            memory: memory::MemoryMeter::new(),
            disk: disk::DiskMeter::new(),
            network: network::NetworkMeter::new(),
        }
    }

    pub fn sample(&mut self) -> Reading {
        Reading {
            cpu: self.cpu.read(),
            gpu: self.gpu.read(),
            memory: self.memory.read(),
            disk: self.disk.read(),
            network: self.network.read(),
        }
    }

    /// Starts the CPU and network measurement over from now. Used after a pause, so the next
    /// sample does not average over the whole time the Mac was locked or asleep.
    pub fn restart_rates(&mut self) {
        self.cpu.restart();
        self.network.restart();
    }
}

impl Default for Sampler {
    fn default() -> Self {
        Self::new()
    }
}

/// How much of a resource one process is using.
#[derive(Clone, Debug, PartialEq)]
pub struct ProcessUsage {
    pub name: String,
    pub usage: Usage,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Usage {
    /// Percent of one CPU core, or of the GPU's time.
    Percent(f64),
    /// Bytes of memory.
    Bytes(u64),
    /// Disk or network traffic.
    Throughput(Throughput),
}

/// The heaviest processes, and the rest in one figure.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProcessList {
    /// Biggest first.
    pub top: Vec<ProcessUsage>,
    /// The processes that did not fit in `top`, added together. `None` if there are none.
    pub others: Option<OtherProcesses>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OtherProcesses {
    pub count: usize,
    pub usage: Usage,
}

/// Figures a popup shows above its processes. Only some sections have any.
#[derive(Clone, Debug, PartialEq)]
pub enum Summary {
    /// The load of each CPU core, grouped by kind of core, fastest kind first.
    CoreGroups(Vec<cpu::CoreGroup>),
    /// Where the installed memory is, and what the processes add up to.
    Memory(memory::MemoryBreakdown),
}

/// Everything a popup shows below its title, as collected at one moment.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Details {
    /// How hot the section's part of the Mac is. `None` for sections without sensors, and on
    /// a Mac that does not report one.
    pub temperature: Option<Temperature>,
    /// `None` for sections without a summary, and while one is waiting for a second sample.
    pub summary: Option<Summary>,
    /// `None` while a rate is still waiting for its second sample.
    pub processes: Option<ProcessList>,
}

/// Where a section's popup gets what it shows. Each section has its own, and it is only asked
/// while the popup is open.
pub trait DetailSource {
    /// Collects what the popup shows right now, listing at most `process_limit` processes.
    fn collect(&mut self, process_limit: usize) -> Details;

    /// Whether anything here is a rate, which needs two samples a moment apart before it can
    /// show a number.
    fn needs_two_samples(&self) -> bool {
        false
    }
}

pub fn detail_source(kind: Kind) -> Box<dyn DetailSource> {
    match kind {
        Kind::Cpu => Box::new(cpu::CpuDetails::new()),
        Kind::Gpu => Box::new(gpu::GpuDetails::new()),
        Kind::Memory => Box::new(memory::MemoryDetails::new()),
        Kind::Disk => Box::new(disk::TopProcesses::default()),
        Kind::Network => Box::new(network::TopProcesses::default()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_parses_its_names() {
        assert_eq!("cpu".parse(), Ok(Kind::Cpu));
        assert_eq!("ram".parse(), Ok(Kind::Memory));
        assert_eq!("net".parse(), Ok(Kind::Network));
        assert_eq!("fans".parse::<Kind>(), Err(UnknownKind));
    }
}
