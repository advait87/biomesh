//! BIO active tamper mesh driver.
//!
//! One BIO core drives fresh random challenges through external wire loops
//! ("lines") and times each loop's edge response to within one 700 MHz fabric
//! cycle. See `main.c` for the BIO side and the wire protocol.
//!
//! The driver is deliberately policy-free: it hands back raw per-round
//! reports. Enrollment, thresholds and tamper decisions live in [`guard`]
//! ([`Detector`], [`MeshGuard`]), which any Xous app can use to protect its own
//! secrets; the same policy is tested against the RTL co-simulation in
//! `biomesh/sim`.
pub mod guard;
mod mesh;
use std::time::{Duration, Instant};

use arbitrary_int::u5;
use bao1x_api::bio::*;
use bao1x_api::bio_resources::*;
use bao1x_api::{IoSetup, IoxDir, IoxEnable, IoxFunction};
use bao1x_hal::bio::{Bio, CoreCsr};
pub use guard::*;
pub use mesh::*;
use utralib::utra::bio_bdma;

pub const MAX_LINES: usize = 8;
pub const DELAY_TIMEOUT: u32 = 0x7FF_FFFF;
const HEADER_TAG: u32 = 0xB10;
/// fabric clock the BIO's x31 counter runs on
pub const FCLK_HZ: u32 = 700_000_000;

/// One mesh line. `drive == sense` makes it a single-pin line (a pad that is
/// discharged then timed while the internal pull-up recharges it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MeshLine {
    pub drive: u8,
    pub sense: u8,
}

impl MeshLine {
    pub fn single(pin: u8) -> Self { Self { drive: pin, sense: pin } }

    pub fn pair(drive: u8, sense: u8) -> Self { Self { drive, sense } }

    pub fn is_single(&self) -> bool { self.drive == self.sense }
}

#[derive(Debug, Clone)]
pub struct MeshReport {
    pub seq: u8,
    pub challenge: u32,
    /// bit i set: line i read back the wrong static level
    pub mismatch: u16,
    /// fabric cycles from drive edge to sense edge, DELAY_TIMEOUT if it never arrived
    pub delays: Vec<u32>,
    /// bit i set: line i was timed on a rising edge
    pub edges: u32,
}

impl MeshReport {
    pub fn delay_ns(&self, i: usize) -> Option<f32> {
        let d = self.delays[i];
        if d >= DELAY_TIMEOUT { None } else { Some(d as f32 * 1e9 / FCLK_HZ as f32) }
    }
}

#[derive(Debug)]
pub enum MeshError {
    Bio(BioError),
    Resource(ResourceError),
    BadConfig,
    Timeout,
    Desync(u32),
}

impl From<BioError> for MeshError {
    fn from(e: BioError) -> Self { MeshError::Bio(e) }
}

impl From<ResourceError> for MeshError {
    fn from(e: ResourceError) -> Self { MeshError::Resource(e) }
}

pub struct Mesh {
    bio_ss: Bio,
    lines: Vec<MeshLine>,
    pins: Vec<u8>,
    _tx_handle: CoreHandle,
    _rx_handle: CoreHandle,
    tx: CoreCsr,
    rx: CoreCsr,
    resource_grant: ResourceGrant,
}

impl Resources for Mesh {
    fn resource_spec() -> ResourceSpec {
        ResourceSpec {
            claimer: "BIO tamper mesh".to_string(),
            cores: vec![CoreRequirement::Any],
            // FIFO0 belongs to dabao-console's BIO loader
            fifos: vec![Fifo::Fifo2, Fifo::Fifo3],
            static_pins: vec![],
            dynamic_pin_count: MAX_LINES as u8,
        }
    }
}

impl Drop for Mesh {
    fn drop(&mut self) {
        for &core in self.resource_grant.cores.iter() {
            self.bio_ss.de_init_core(core).ok();
        }
        for &p in self.pins.iter() {
            self.bio_ss.release_dynamic_pin(p, &Mesh::resource_spec().claimer).ok();
        }
        self.bio_ss.release_resources(self.resource_grant.grant_id).ok();
    }
}

impl Mesh {
    /// `settle` and `timeout` are in 700 MHz fabric cycles.
    pub fn new(lines: &[MeshLine], settle: u32, timeout: u32) -> Result<Self, MeshError> {
        if lines.is_empty() || lines.len() > MAX_LINES {
            return Err(MeshError::BadConfig);
        }
        let mut pins: Vec<u8> = Vec::new();
        for l in lines {
            for p in [l.drive, l.sense] {
                if p > 31 {
                    return Err(MeshError::BadConfig);
                }
                if !pins.contains(&p) {
                    pins.push(p);
                }
            }
        }
        if pins.len() > MAX_LINES {
            return Err(MeshError::BadConfig);
        }

        // Pads: GPIO function, schmitt trigger on, pull-up on. The pull-up is
        // what recharges single-pin lines and what a cut two-pin line floats to.
        let iox = bao1x_api::iox::IoxHal::new();
        for &p in pins.iter() {
            let (port, pin) = bio_bit_to_port_and_pin(u5::new(p));
            let is_sense = lines.iter().any(|l| l.sense == p);
            iox.setup_pin(
                port,
                pin,
                Some(if is_sense { IoxDir::Input } else { IoxDir::Output }),
                Some(IoxFunction::Gpio),
                Some(IoxEnable::Enable),
                Some(IoxEnable::Enable),
                None,
                None,
            );
        }

        let mut bio_ss = Bio::new();
        let resource_grant = bio_ss.claim_resources(&Self::resource_spec())?;
        // The first single-pin line (if any) clocks this core's quantum, so the
        // BIO can halt on its rising edge and timestamp it exactly (captouch's
        // trick). Other timing comes from the free-running x31 counter.
        let qpin = lines.iter().find(|l| l.is_single()).map(|l| l.drive);
        let config = CoreConfig {
            clock_mode: match qpin {
                Some(p) => ClockMode::ExternalPin(BioPin::new(p)),
                None => ClockMode::FixedDivider(0, 0),
            },
        };
        bio_ss.init_core(resource_grant.cores[0], mesh_bio_code(), config)?;

        let mut io_config = IoConfig::default();
        for &p in pins.iter() {
            bio_ss.claim_dynamic_pin(p, &Mesh::resource_spec().claimer)?;
            io_config.mapped |= 1 << p as u32;
        }
        io_config.mode = IoConfigMode::SetOnly;
        bio_ss.setup_io_config(io_config).unwrap();

        // safety: the handles are stored in the object alongside their CSR views
        let tx_handle = unsafe { bio_ss.get_core_handle(Fifo::Fifo2) }?.expect("Didn't get FIFO2 handle");
        let rx_handle = unsafe { bio_ss.get_core_handle(Fifo::Fifo3) }?.expect("Didn't get FIFO3 handle");
        let mut tx = CoreCsr::from_handle(&tx_handle);
        let rx = CoreCsr::from_handle(&rx_handle);

        bio_ss.set_core_run_state(&resource_grant, true);

        // configuration block (FIFO is 8 deep; the core drains it as we write)
        let mut cfg: Vec<u32> = vec![lines.len() as u32];
        cfg.extend(lines.iter().map(|l| 1u32 << l.drive));
        cfg.extend(lines.iter().map(|l| 1u32 << l.sense));
        cfg.push(settle);
        cfg.push(timeout);
        cfg.push(qpin.map(|p| 1u32 << p).unwrap_or(0));
        for w in cfg {
            let start = Instant::now();
            while tx.csr.rf(bio_bdma::SFR_FLEVEL_PCLK_REGFIFO_LEVEL2) >= 7 {
                if start.elapsed() > Duration::from_millis(100) {
                    return Err(MeshError::Timeout);
                }
            }
            tx.csr.wo(bio_bdma::SFR_TXF2, w);
        }

        Ok(Self {
            bio_ss,
            lines: lines.to_vec(),
            pins,
            tx,
            rx,
            _tx_handle: tx_handle,
            _rx_handle: rx_handle,
            resource_grant,
        })
    }

    pub fn lines(&self) -> &[MeshLine] { &self.lines }

    fn pop(&mut self, deadline: Instant) -> Result<u32, MeshError> {
        while self.rx.csr.rf(bio_bdma::SFR_FLEVEL_PCLK_REGFIFO_LEVEL3) == 0 {
            if Instant::now() > deadline {
                return Err(MeshError::Timeout);
            }
        }
        Ok(self.rx.csr.r(bio_bdma::SFR_RXF3))
    }

    /// Run one probe round with a fresh challenge (use the TRNG!).
    pub fn round(&mut self, challenge: u32, timeout: Duration) -> Result<MeshReport, MeshError> {
        let deadline = Instant::now() + timeout;
        self.tx.csr.wo(bio_bdma::SFR_TXF2, challenge);
        let hdr = self.pop(deadline)?;
        if hdr >> 20 != HEADER_TAG {
            return Err(MeshError::Desync(hdr));
        }
        let mut delays = Vec::with_capacity(self.lines.len());
        let mut edges = 0u32;
        for i in 0..self.lines.len() {
            let w = self.pop(deadline)?;
            if (w >> 28) as usize != i {
                return Err(MeshError::Desync(w));
            }
            if (w >> 27) & 1 != 0 {
                edges |= 1 << i;
            }
            delays.push(w & DELAY_TIMEOUT);
        }
        Ok(MeshReport { seq: ((hdr >> 12) & 0xFF) as u8, challenge, mismatch: (hdr & 0xFFF) as u16, delays, edges })
    }
}
