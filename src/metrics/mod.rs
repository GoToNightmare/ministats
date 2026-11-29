//! What the meter measures: one module per section, each with its system-wide reading and its
//! list of top processes. Nothing in here knows about the menu bar or about how numbers are
//! written out; that is the job of [`crate::view`].

pub mod cpu;
pub mod disk;
pub mod gpu;
pub mod memory;
pub mod network;
mod processes;
mod rates;

use std::str::FromStr;

/// The sections of the meter, in menu bar order from left to right.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Cpu,
    Gpu,
    Memory,
    Disk,
    Network,
}

impl Kind {
    pub const ALL: [Kind; 5] = [
        Kind::Cpu,
        Kind::Gpu,
        Kind::Memory,
        Kind::Disk,
        Kind::Network,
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

/// Where a section's popup gets what it shows. Each section has its own, and it is only asked
/// while the popup is open.
pub trait DetailSource {
    /// The heaviest processes, biggest first, at most `limit` of them. `None` while a rate is
    /// still waiting for its second sample.
    fn top_processes(&mut self, limit: usize) -> Option<Vec<ProcessUsage>>;

    /// The load of each CPU core, grouped by kind of core, fastest kind first. `None` for every
    /// section but CPU, and while waiting for a second sample.
    fn core_groups(&mut self) -> Option<Vec<cpu::CoreGroup>> {
        None
    }

    /// Whether anything here is a rate, which needs two samples a moment apart before it can
    /// show a number.
    fn needs_two_samples(&self) -> bool {
        false
    }
}

pub fn detail_source(kind: Kind) -> Box<dyn DetailSource> {
    match kind {
        Kind::Cpu => Box::new(cpu::CpuDetails::new()),
        Kind::Gpu => Box::new(gpu::TopProcesses::default()),
        Kind::Memory => Box::new(memory::TopProcesses),
        Kind::Disk => Box::new(disk::TopProcesses::default()),
        Kind::Network => Box::new(network::TopProcesses::default()),
    }
}

/// Everything a popup shows below its title, as collected at one moment.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Details {
    /// See [`DetailSource::core_groups`].
    pub core_groups: Option<Vec<cpu::CoreGroup>>,
    /// See [`DetailSource::top_processes`].
    pub processes: Option<Vec<ProcessUsage>>,
}

impl Details {
    pub fn collect(source: &mut dyn DetailSource, process_limit: usize) -> Self {
        Details {
            core_groups: source.core_groups(),
            processes: source.top_processes(process_limit),
        }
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
