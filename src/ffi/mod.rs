//! Bindings to the macOS system libraries, behind safe wrappers.
//!
//! Every `extern` declaration of the app lives under this module, and every wrapper releases
//! what it owns: the process runs for days, so nothing may leak.

pub mod core_foundation;
pub mod dispatch;
pub mod iokit;
pub mod mach;
pub mod smc;
pub mod sysctl;
