//! The gateway for agents that run elsewhere, for people without a server. It
//! runs inside the app, and Tailscale lets only the person's own network in.

use std::{
    net::SocketAddr,
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
};

use vault_agents::{
    gateway::{self, Running},
    tailnet::Reach,
};

use super::*;

const DOWNLOAD: &str = "https://tailscale.com/download";
/// How often it looks again while the person does something about it.
const SOON: Duration = Duration::from_millis(if cfg!(test) { 100 } else { 5000 });
const LATER: Duration = Duration::from_secs(60);
/// It can be turned off there at any time.
const CHECK: Duration = Duration::from_secs(5 * 60);
const ANSWER_AFTER: Duration = Duration::from_secs(20);

type Found = std::result::Result<Reach, String>;

#[derive(Default)]
pub(super) struct Gate {
    running: Option<Running>,
    /// Another program is where the gateway should be.
    busy: bool,
    found: Option<Found>,
    looked: Option<Instant>,
    job: Option<Receiver<Found>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GateState {
    /// It was never needed.
    #[default]
    Unused,
    Closed,
    Looking,
    /// There is no Tailscale here.
    Missing,
    /// Tailscale is off, or nobody has logged in to it.
    Off,
    /// HTTPS has to be allowed there.
    Allow,
    Open,
    Busy,
    Failed,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GateView {
    pub state: GateState,
    pub address: String,
    pub why: String,
}

impl Desk {
    pub(super) fn set_gate(&mut self, on: bool) -> Result<()> {
        self.settings.gate = Some(on);
        self.save_settings()?;
        match on {
            true => self.open_gate(),
            false => self.close_gate(),
        }
        Ok(())
    }

    /// Also when the app starts, if it was open before.
    pub(super) fn open_gate(&mut self) {
        if self.settings.gate != Some(true) || self.gate.running.is_some() {
            return;
        }
        let options = gateway::Options {
            listen: self.computer.gate(),
            answer_after: ANSWER_AFTER,
        };
        self.gate = Gate::default();
        match gateway::start(self.home.clone(), options) {
            Ok(running) => self.gate.running = Some(running),
            Err(_) => self.gate.busy = true,
        }
        self.look_for_reach();
    }

    fn close_gate(&mut self) {
        let gate = std::mem::take(&mut self.gate);
        if let (Some(running), Some(tailscale)) = (&gate.running, self.computer.tailscale()) {
            let at = running.at;
            // Nothing answers there anymore, so it may take its time or fail.
            thread::spawn(move || drop(tailscale.close(at)));
        }
    }

    /// For good, when the person logs out.
    pub(super) fn forget_gate(&mut self) {
        self.close_gate();
        self.settings.gate = None;
    }

    pub(super) fn gate_page(&mut self) -> Result<()> {
        let page = match &self.gate.found {
            Some(Ok(Reach::Allow(page))) => page.clone(),
            _ => DOWNLOAD.into(),
        };
        self.computer.open_page(&page)
    }

    fn look_for_reach(&mut self) {
        let Some(running) = &self.gate.running else {
            return;
        };
        self.gate.looked = Some(Instant::now());
        let Some(tailscale) = self.computer.tailscale() else {
            self.gate.found = Some(Ok(Reach::Missing));
            return;
        };
        let (at, (sender, found)): (SocketAddr, _) = (running.at, mpsc::channel());
        thread::spawn(move || {
            let reach = tailscale.open(at).map_err(|error| error.to_string());
            // Nobody waits for it when the gateway is closed.
            let _ = sender.send(reach);
        });
        self.gate.job = Some(found);
    }

    #[cfg(all(test, unix))]
    pub fn gate_at(&self) -> Option<SocketAddr> {
        self.gate.running.as_ref().map(|running| running.at)
    }

    /// Once a second. Whether there is something new to show.
    pub(super) fn tick_gate(&mut self) -> bool {
        let before = self.gate_view();
        if self.settings.gate == Some(true) && self.gate.busy {
            // The other program may be gone by now.
            if self.gate.looked.is_none_or(|at| at.elapsed() > LATER) {
                self.gate.busy = false;
                self.open_gate();
                self.gate.looked = Some(Instant::now());
            }
            return before != self.gate_view();
        }
        if let Some(job) = &self.gate.job {
            self.gate.found = match job.try_recv() {
                Ok(found) => Some(found),
                Err(TryRecvError::Empty) => return false,
                Err(TryRecvError::Disconnected) => Some(Err("it did not say why".into())),
            };
            self.gate.job = None;
            return before != self.gate_view();
        }
        let wait = match &self.gate.found {
            Some(Ok(Reach::At(_))) => CHECK,
            _ if self.last_use.elapsed() < CHECK => SOON,
            _ => LATER,
        };
        if self.gate.looked.is_some_and(|at| at.elapsed() > wait) {
            self.look_for_reach();
        }
        before != self.gate_view()
    }

    pub(super) fn gate_view(&self) -> GateView {
        let state = |state| GateView {
            state,
            ..GateView::default()
        };
        match (self.settings.gate, &self.gate.found) {
            (None, _) => state(GateState::Unused),
            (Some(false), _) => state(GateState::Closed),
            _ if self.gate.busy => state(GateState::Busy),
            (_, None) => state(GateState::Looking),
            (_, Some(Ok(Reach::Missing))) => state(GateState::Missing),
            (_, Some(Ok(Reach::Off))) => state(GateState::Off),
            (_, Some(Ok(Reach::Allow(_)))) => state(GateState::Allow),
            (_, Some(Ok(Reach::At(address)))) => GateView {
                address: address.clone(),
                ..state(GateState::Open)
            },
            (_, Some(Err(why))) => GateView {
                why: why.clone(),
                ..state(GateState::Failed)
            },
        }
    }
}
