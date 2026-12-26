//! The broker holds the keys of this machine's agents and decides what each
//! one gets. One broker serves all agents.
//!
//! Item contents stay sealed in memory and are opened one at a time.

use std::{
    collections::{HashMap, HashSet},
    io::BufReader,
    process::exit,
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    thread,
    time::{Duration, Instant},
};

use interprocess::local_socket::{prelude::*, Stream};
use uuid::Uuid;
use vault_api::{Blob, ForPhone, SharedItem, Use};
use vault_client::{asks::Question, plain, AgentLogin, Decision, Error::Refused, Request};
use vault_core::{
    code::{Code, Purpose},
    item::{Item, Kind, Rule},
    passkey::{Passkey, Registration, Signed},
    totp::Totp,
};

use crate::{
    home::{Home, SavedPlan, UseRecord},
    now,
    reference::{pick, Field, Reference, SCHEME},
    wire::{self, Answer, Ask, Call, Filled, Found, FoundItem, PasskeyUse, Waiting, What},
    Result,
};

/// How old the list of shares may be before the server is asked again. It is
/// also how long a share can outlive being taken back.
const FRESH: u64 = 15;
/// After this long without the server, nothing is handed out.
const OFFLINE: u64 = 15 * 60;
const MOST_WAITING: usize = 10;
const IDLE: u64 = 60 * 60;
/// A code that runs out sooner than this is not worth handing out.
const CODE_MARGIN: u64 = 5;
/// Time for a browser to get from the password to the one-time code.
const LOGIN_TAKES: u64 = 5 * 60;
/// How often the server is asked for an answer from elsewhere.
const ELSEWHERE_EVERY: Duration = Duration::from_secs(2);
const LONGEST_CODE_WAIT: u64 = 180;

struct Broker {
    home: Home,
    agents: Mutex<HashMap<[u8; 32], Arc<Agent>>>,
    waiting: Mutex<HashMap<Uuid, Pending>>,
    answered: Condvar,
    /// The last period whose code was handed out, for each item. Sites accept
    /// a code only once, so two agents must not get the same one.
    codes: Mutex<HashMap<Uuid, u64>>,
    last_use: Mutex<u64>,
}

struct Agent {
    home: Home,
    login: AgentLogin,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    seq: Option<u64>,
    items: HashMap<Uuid, Arc<Held>>,
    damaged: usize,
    /// When the server was last asked, and when it last answered.
    asked: u64,
    answered: u64,
    /// What may be used without asking the owner again. The same as on disk.
    plans: Vec<SavedPlan>,
    /// Items whose login just began, and until when it can have a code.
    logins: HashMap<Uuid, u64>,
}

struct Held {
    shared: SharedItem,
    name: String,
    username: String,
    urls: Vec<String>,
    fields: Vec<Field>,
    passkeys: Vec<String>,
}

impl Held {
    fn found(&self, id: Uuid, reference: String, asks: bool) -> FoundItem {
        FoundItem {
            id,
            reference: format!("{SCHEME}{reference}"),
            name: self.name.clone(),
            username: self.username.clone(),
            urls: self.urls.clone(),
            fields: self.fields.clone(),
            asks,
            browser: self.shared.browser,
            passkeys: self.passkeys.clone(),
        }
    }
}

impl Held {
    fn check_browser(&self) -> Result<()> {
        match self.shared.browser {
            true => Ok(()),
            false => Err(format!(
                "\"{}\" is not shared for your browser. The owner can change that with: \
                 hv share --browser",
                self.name
            )
            .into()),
        }
    }
}

struct Pending {
    agent: Arc<Agent>,
    about: Request,
    sealed: Blob,
    decision: Option<Decision>,
}

pub fn run(home: Home, idle_exit: bool) -> Result<()> {
    let listening = wire::listen(&home, wire::BROKER)?.ok_or("a broker is already running")?;
    let broker = Arc::new(Broker {
        home,
        agents: Mutex::default(),
        waiting: Mutex::default(),
        answered: Condvar::new(),
        codes: Mutex::default(),
        last_use: Mutex::new(now()),
    });
    if idle_exit {
        let broker = broker.clone();
        thread::spawn(move || loop {
            thread::sleep(Duration::from_secs(60));
            if broker.is_idle() {
                exit(0);
            }
        });
    }
    for stream in listening.listener.incoming() {
        match stream {
            Ok(stream) => {
                let broker = broker.clone();
                // Failing here means that the caller went away.
                thread::spawn(move || broker.serve(stream));
            }
            Err(_) => thread::sleep(Duration::from_millis(10)),
        }
    }
    Ok(())
}

impl Broker {
    fn serve(self: &Arc<Self>, stream: Stream) -> Result<()> {
        let mut stream = BufReader::new(stream);
        while let Some(call) = wire::receive::<Call>(&mut stream)? {
            if call.version != env!("CARGO_PKG_VERSION") {
                wire::send(stream.get_mut(), &Answer::OtherVersion)?;
                exit(0);
            }
            *lock(&self.last_use) = now();
            let answer = self
                .answer(call.ask, || wire::send(stream.get_mut(), &Answer::Asking))
                .unwrap_or_else(|error| Answer::Failed(error.to_string()));
            wire::send(stream.get_mut(), &answer)?;
        }
        Ok(())
    }

    fn answer(self: &Arc<Self>, ask: Ask, on_asking: impl FnMut() -> Result<()>) -> Result<Answer> {
        match ask {
            Ask::Forget { ticket } => {
                let id = Code::parse(&ticket)?.proof(Purpose::AgentTicket);
                lock(&self.agents).remove(&id);
                Ok(Answer::Done)
            }
            Ask::ForgetAll => {
                lock(&self.agents).clear();
                Ok(Answer::Done)
            }
            Ask::Known { ticket } => self.agent(&ticket).map(|_| Answer::Done),
            Ask::Item { ticket, item } => {
                let agent = self.agent(&ticket)?;
                agent.refresh(FRESH)?;
                let held = agent.pick(&item)?;
                let id = held.shared.item;
                let asks = !agent.needs_approval(&[id], What::Use).is_empty();
                Ok(Answer::Item(held.found(id, id.to_string(), asks)))
            }
            Ask::Find {
                ticket,
                query,
                skip,
                limit,
            } => {
                let agent = self.agent(&ticket)?;
                agent.refresh(FRESH)?;
                Ok(Answer::Found(agent.find(&query, skip, limit)))
            }
            Ask::Fill {
                ticket,
                references,
                purpose,
                command,
                wait,
                what,
            } => {
                let agent = self.agent(&ticket)?;
                let request = Request {
                    items: Vec::new(),
                    purpose,
                    command,
                    ..Request::default()
                };
                self.fill(&agent, &references, request, wait, what, on_asking)
                    .map(Answer::Filled)
            }
            Ask::NewPasskey {
                about,
                user_id,
                user_name,
                exclude,
            } => {
                let passkey = Passkey::generate(&about.rp_id, &user_id, &user_name)?;
                self.new_passkey(about, passkey, &exclude, on_asking)
                    .map(Answer::NewPasskey)
            }
            Ask::SignPasskey {
                about,
                client_data,
                allow,
            } => self
                .sign_passkey(about, &client_data, &allow, on_asking)
                .map(Answer::Signed),
            Ask::Plan {
                ticket,
                items,
                lasts,
                purpose,
                wait,
            } => {
                let agent = self.agent(&ticket)?;
                agent.refresh(FRESH)?;
                let held = items
                    .iter()
                    .map(|item| Ok(agent.pick(item)?.shared.item))
                    .collect::<Result<Vec<_>>>()?;
                let request = Request {
                    items: held,
                    purpose,
                    command: "nothing yet".into(),
                    plan: Some(lasts),
                    ..Request::default()
                };
                let decision = self.wait_for_owner(&agent, &request, wait, on_asking)?;
                let plan = decision.plan.ok_or("the owner did not allow the plan")?;
                Ok(Answer::Planned(plan.until))
            }
            Ask::StopPlans { agent, item } => {
                let goes_on = |id: &Uuid| item.is_some_and(|item| item != *id);
                let agents = lock(&self.agents);
                match agents.values().find(|one| one.login.account == agent) {
                    Some(known) => known.narrow_plans(&mut lock(&known.state), goes_on)?,
                    None => {
                        let mut plans = self.home.plans(agent);
                        narrow(&mut plans, goes_on);
                        self.home.save_plans(agent, &plans)?;
                    }
                }
                Ok(Answer::Done)
            }
            Ask::Waiting => {
                let waiting = lock(&self.waiting);
                let open = waiting.iter().filter(|(_, one)| one.decision.is_none());
                Ok(Answer::Waiting(
                    open.map(|(id, one)| Waiting {
                        request: *id,
                        agent: one.agent.login.account,
                        sealed: one.sealed.clone(),
                    })
                    .collect(),
                ))
            }
            Ask::Decide { request, sealed } => {
                self.decide(request, sealed, None)?;
                Ok(Answer::Done)
            }
        }
    }

    fn decide(&self, request: Uuid, sealed: Blob, phone: Option<Uuid>) -> Result<()> {
        let mut waiting = lock(&self.waiting);
        let one = waiting.get_mut(&request).ok_or(wire::NOT_WAITING)?;
        // Fails unless the owner's key or phone made it, for this request.
        let decision = self.read_decision(&one.agent.login, request, &sealed, phone)?;
        if one.decision.is_some() {
            return Err("it was answered already".into());
        }
        if phone.is_some() && !may_say(&decision, &one.about) {
            return Err("a phone allowed more than was asked for".into());
        }
        // Before the owner hears that it worked.
        if let Some(plan) = decision.plan.clone().filter(|_| decision.allow) {
            one.agent.keep_plan(SavedPlan {
                request,
                sealed,
                plan,
                phone,
            })?;
        }
        one.decision = Some(decision);
        self.answered.notify_all();
        Ok(())
    }

    fn read_decision(
        &self,
        login: &AgentLogin,
        request: Uuid,
        sealed: &Blob,
        phone: Option<Uuid>,
    ) -> Result<Decision> {
        let Some(phone) = phone else {
            return Ok(login.decision(request, sealed)?);
        };
        let phones = self.home.phones(login.account);
        let phone = phones.iter().find(|one| one.phone == phone);
        let phone = phone.ok_or("the owner took this phone away")?;
        Ok(login.phone_decision(phone, request, sealed)?)
    }

    /// Lets the owner answer through the server as well, until someone does.
    fn ask_elsewhere(&self, agent: &Agent, id: Uuid, sealed: Blob, request: &Request, wait: u64) {
        let login = &agent.login;
        let end = Instant::now() + Duration::from_secs(wait);
        // Without the server, only this computer can answer.
        let Ok(phones) = agent.look_for_phones() else {
            return;
        };
        let question = agent.question(request);
        if login
            .ask_elsewhere(id, sealed, &question, &phones, wait)
            .is_err()
        {
            return;
        }
        loop {
            let waiting = lock(&self.waiting);
            let (waiting, _) = self
                .answered
                .wait_timeout_while(waiting, ELSEWHERE_EVERY, |waiting| is_open(waiting, id))
                .unwrap_or_else(PoisonError::into_inner);
            if !is_open(&waiting, id) || Instant::now() > end {
                break;
            }
            drop(waiting);
            match login.answer_from_elsewhere(id) {
                Ok(Some(answer)) => {
                    // One that does not count changes nothing: the owner can
                    // still answer on this computer.
                    let _ = self.decide(id, answer.sealed, answer.phone);
                    break;
                }
                Err(Refused { .. }) => return,
                Ok(None) | Err(_) => {}
            }
        }
        // It runs out by itself when this fails.
        let _ = login.end_ask(id);
    }

    fn agent(&self, ticket: &str) -> Result<Arc<Agent>> {
        let ticket = Code::parse(ticket).map_err(|_| "HV_AGENT is not a valid ticket")?;
        let id = ticket.proof(Purpose::AgentTicket);
        if let Some(agent) = lock(&self.agents).get(&id) {
            return Ok(agent.clone());
        }
        let login = self.home.agent(&ticket)?;
        let state = State {
            plans: self.saved_plans(&login),
            ..State::default()
        };
        let mut agents = lock(&self.agents);
        let agent = agents.entry(id).or_insert_with(|| {
            Arc::new(Agent {
                home: self.home.clone(),
                login,
                state: Mutex::new(state),
            })
        });
        Ok(agent.clone())
    }

    /// Only what the owner sealed counts. The file can take items away from it,
    /// but not add any.
    fn saved_plans(&self, login: &AgentLogin) -> Vec<SavedPlan> {
        let saved = self.home.plans(login.account);
        let checked = saved.into_iter().filter_map(|mut one| {
            let decision = self.read_decision(login, one.request, &one.sealed, one.phone);
            let decision = decision.ok()?;
            let mut plan = decision.plan.filter(|_| decision.allow)?;
            plan.items.retain(|item| one.plan.items.contains(item));
            one.plan = plan;
            Some(one)
        });
        checked.collect()
    }

    fn fill(
        self: &Arc<Self>,
        agent: &Arc<Agent>,
        references: &[Reference],
        mut request: Request,
        wait: u64,
        what: What,
        on_asking: impl FnMut() -> Result<()>,
    ) -> Result<Vec<Filled>> {
        agent.refresh(FRESH)?;
        // Check everything first, so the owner is not asked in vain.
        let mut ids = Vec::new();
        for reference in references {
            let held = agent.pick(&reference.item)?;
            if !held.fields.contains(&reference.field) {
                return Err(format!("\"{}\" has no {}", held.name, reference.field.name()).into());
            }
            if matches!(what, What::Login | What::LoginCode) {
                held.check_browser()?;
            }
            ids.push(held.shared.item);
        }
        let log = |request: &Request| {
            let uses: Vec<_> = references
                .iter()
                .zip(&ids)
                .map(|(reference, id)| UseRecord {
                    at: now(),
                    agent: agent.login.name().into(),
                    item: *id,
                    field: reference.field.name().into(),
                    command: request.command.chars().take(200).collect(),
                    purpose: request.purpose.chars().take(200).collect(),
                })
                .collect();
            self.home.log_uses(&uses)
        };
        let approved = match what {
            What::LoginCode => agent.take_logins(&ids)?,
            _ => agent.needs_approval(&ids, what),
        };
        if !approved.is_empty() && what != What::LoginCode {
            request.items = approved.iter().copied().collect();
            request.change = what == What::Change;
            self.wait_for_owner(agent, &request, wait, on_asking)?;
            // The owner may have changed their mind about sharing meanwhile.
            agent.refresh(0)?;
        }
        if what == What::Login {
            let until = now() + LOGIN_TAKES;
            let began = ids.iter().map(|id| (*id, until));
            lock(&agent.state).logins.extend(began);
        }
        // Nothing is handed out that is not in the log.
        log(&request)?;
        references
            .iter()
            .zip(&ids)
            .map(|(reference, id)| {
                let (held, item) = agent.open(*id, &approved)?;
                let value = reference
                    .field
                    .of(&item)
                    .ok_or("the item was just changed. Try again")?;
                if reference.field != Field::Totp {
                    return Ok(Filled {
                        value: value.into(),
                        seconds: None,
                    });
                }
                let totp = Totp::parse(value)
                    .map_err(|_| format!("\"{}\" has no valid one-time code setup", held.name))?;
                self.one_time_code(*id, &totp)
            })
            .collect()
    }

    /// The owner's side saves it, because an agent cannot change an item.
    fn new_passkey(
        self: &Arc<Self>,
        about: PasskeyUse,
        passkey: Passkey,
        exclude: &[String],
        on_asking: impl FnMut() -> Result<()>,
    ) -> Result<Registration> {
        let agent = self.agent(&about.ticket)?;
        agent.refresh(FRESH)?;
        let held = agent.pick(&about.item)?;
        held.check_browser()?;
        let item = agent.login.open(&held.shared)?;
        if passkeys(&item).iter().any(|one| exclude.contains(&one.id)) {
            return Err("the item has a passkey for this account already".into());
        }
        let id = held.shared.item;
        let request = Request {
            items: vec![id],
            purpose: about.purpose,
            command: about.command,
            passkey: Some(passkey.clone()),
            ..Request::default()
        };
        self.wait_for_owner(&agent, &request, about.wait, on_asking)?;
        agent.refresh(0)?;
        let (_, item) = agent.open(id, &HashSet::from([id]))?;
        if !passkeys(&item).contains(&passkey) {
            return Err("the passkey was not saved. Try again".into());
        }
        self.log_passkey(&agent, id, &request)?;
        Ok(passkey.register()?)
    }

    fn sign_passkey(
        self: &Arc<Self>,
        about: PasskeyUse,
        client_data: &str,
        allow: &[String],
        on_asking: impl FnMut() -> Result<()>,
    ) -> Result<Signed> {
        let agent = self.agent(&about.ticket)?;
        agent.refresh(FRESH)?;
        let held = agent.pick(&about.item)?;
        held.check_browser()?;
        let id = held.shared.item;
        let find = |item: &Item| {
            let fits = |one: &&Passkey| {
                one.rp_id == about.rp_id && (allow.is_empty() || allow.contains(&one.id))
            };
            // The newest one is the most likely to be known to the site.
            passkeys(item).iter().rev().find(fits).cloned()
        };
        let missing = || format!("\"{}\" has no passkey for this site", held.name);
        find(&agent.login.open(&held.shared)?).ok_or_else(missing)?;
        // As a second step it belongs to the login that the owner just allowed.
        let approved = match agent.is_logging_in(id) {
            true => HashSet::from([id]),
            false => agent.needs_approval(&[id], What::Login),
        };
        let request = Request {
            items: vec![id],
            purpose: about.purpose,
            command: about.command,
            ..Request::default()
        };
        if !approved.is_empty() && !agent.is_logging_in(id) {
            self.wait_for_owner(&agent, &request, about.wait, on_asking)?;
            agent.refresh(0)?;
        }
        self.log_passkey(&agent, id, &request)?;
        let (_, item) = agent.open(id, &approved)?;
        let passkey = find(&item).ok_or_else(missing)?;
        Ok(passkey.sign(client_data.as_bytes())?)
    }

    fn log_passkey(&self, agent: &Agent, item: Uuid, request: &Request) -> Result<()> {
        self.home.log_uses(&[UseRecord {
            at: now(),
            agent: agent.login.name().into(),
            item,
            field: "passkey".into(),
            command: request.command.chars().take(200).collect(),
            purpose: request.purpose.chars().take(200).collect(),
        }])
    }

    fn wait_for_owner(
        self: &Arc<Self>,
        agent: &Arc<Agent>,
        request: &Request,
        wait: u64,
        mut on_asking: impl FnMut() -> Result<()>,
    ) -> Result<Decision> {
        if agent.login.has_parcel() {
            return Err(wire::CANNOT_ASK.into());
        }
        let id = Uuid::new_v4();
        let sealed = agent.login.ask(id, request)?;
        let mut waiting = lock(&self.waiting);
        let own = waiting
            .values()
            .filter(|one| Arc::ptr_eq(&one.agent, agent));
        if own.count() >= MOST_WAITING {
            return Err("too many requests are waiting for the owner already".into());
        }
        waiting.insert(
            id,
            Pending {
                agent: agent.clone(),
                about: request.clone(),
                sealed: sealed.clone(),
                decision: None,
            },
        );
        drop(waiting);
        if agent.login.has_elsewhere() {
            let (broker, agent, request) = (self.clone(), agent.clone(), request.clone());
            thread::spawn(move || broker.ask_elsewhere(&agent, id, sealed, &request, wait));
        }
        // If the agent is gone already, the wait below just runs out.
        let _ = on_asking();
        let end = Instant::now() + Duration::from_secs(wait);
        let mut waiting = lock(&self.waiting);
        let decision = loop {
            if let Some(decision) = waiting.get_mut(&id).and_then(|one| one.decision.take()) {
                break Some(decision);
            }
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break None;
            }
            waiting = self
                .answered
                .wait_timeout(waiting, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        };
        waiting.remove(&id);
        drop(waiting);
        match decision {
            None => Err(wire::NO_ANSWER.into()),
            Some(Decision { allow: false, .. }) => Err(wire::SAID_NO.into()),
            Some(decision) => Ok(decision),
        }
    }

    /// Waits for the next code when the current one is about to run out, or
    /// was handed out before.
    fn one_time_code(&self, item: Uuid, totp: &Totp) -> Result<Filled> {
        let period = totp.period();
        let (start, wait) = {
            let mut codes = lock(&self.codes);
            let step = next_step(now(), period, codes.get(&item).copied());
            let start = step * period;
            let wait = start.saturating_sub(now());
            if wait > LONGEST_CODE_WAIT {
                return Err("too many agents want a code for this item. Try again later".into());
            }
            codes.insert(item, step);
            (start, wait)
        };
        thread::sleep(Duration::from_secs(wait));
        while now() < start {
            thread::sleep(Duration::from_millis(50));
        }
        let (value, _) = totp.code(start);
        Ok(Filled {
            value,
            seconds: Some((start + period).saturating_sub(now())),
        })
    }

    fn is_idle(&self) -> bool {
        now().saturating_sub(*lock(&self.last_use)) > IDLE && lock(&self.waiting).is_empty()
    }
}

fn is_open(waiting: &HashMap<Uuid, Pending>, id: Uuid) -> bool {
    waiting.get(&id).is_some_and(|one| one.decision.is_none())
}

/// A phone answers what it was asked and nothing beyond that.
fn may_say(decision: &Decision, asked: &Request) -> bool {
    let plan = decision.plan.as_ref().is_none_or(|plan| {
        plan.items.iter().all(|item| asked.items.contains(item)) && (asked.change || !plan.changes)
    });
    !decision.allow || (plan && asked.passkey.is_none())
}

/// Takes items out of plans, and says whether there were any.
fn narrow(plans: &mut Vec<SavedPlan>, goes_on: impl Fn(&Uuid) -> bool) -> bool {
    let count = |plans: &[SavedPlan]| plans.iter().map(|one| one.plan.items.len()).sum::<usize>();
    let before = count(plans);
    for one in plans.iter_mut() {
        one.plan.items.retain(&goes_on);
    }
    plans.retain(|one| !one.plan.items.is_empty());
    count(plans) != before
}

fn passkeys(item: &Item) -> &[Passkey] {
    match &item.kind {
        Kind::Login(login) => &login.passkeys,
        _ => &[],
    }
}

/// Which period's code to hand out at `now`.
fn next_step(now: u64, period: u64, last: Option<u64>) -> u64 {
    let current = if period - now % period <= CODE_MARGIN.min(period / 2) {
        now / period + 1
    } else {
        now / period
    };
    last.map_or(current, |last| current.max(last + 1))
}

impl Agent {
    /// Asks the server for changes when the last time was `age` seconds ago.
    fn refresh(&self, age: u64) -> Result<()> {
        let mut state = lock(&self.state);
        let time = now();
        // A file is here already, and may be a new one.
        let age = if self.login.has_parcel() { 0 } else { age };
        // A clock that was set back must not make old data look fresh.
        if time.abs_diff(state.asked) >= age {
            state.asked = time;
            match self.login.shared(state.seq) {
                Ok(shared) => {
                    state.answered = time;
                    state.seq = Some(shared.seq);
                    if let Some(items) = shared.items {
                        self.take(&mut state, items)?;
                    }
                    self.check_phones(&mut state)?;
                }
                Err(error) if error.is_logged_out() => {
                    *state = State::default();
                    return Err("the owner stopped this agent, or moved it elsewhere".into());
                }
                Err(error) if time.abs_diff(state.answered) > OFFLINE => {
                    return Err(error.into());
                }
                Err(_) => {}
            }
        } else if time.abs_diff(state.answered) > OFFLINE {
            return Err("the server cannot be reached. Try again in a moment".into());
        }
        Ok(())
    }

    fn look_for_phones(&self) -> Result<Vec<ForPhone>> {
        let phones = self.login.phones()?;
        let account = self.login.account;
        if phones != self.home.phones(account) {
            self.home.save_phones(account, &phones)?;
        }
        Ok(phones)
    }

    /// What a phone allowed ends when the owner takes the phone away.
    fn check_phones(&self, state: &mut State) -> Result<()> {
        if state.plans.iter().all(|one| one.phone.is_none()) {
            return Ok(());
        }
        let Ok(phones) = self.look_for_phones() else {
            return Ok(());
        };
        let before = state.plans.len();
        let known = |id: Uuid| phones.iter().any(|phone| phone.phone == id);
        state.plans.retain(|one| one.phone.is_none_or(known));
        match state.plans.len() == before {
            true => Ok(()),
            false => self.home.save_plans(self.login.account, &state.plans),
        }
    }

    fn question(&self, request: &Request) -> Question {
        let state = lock(&self.state);
        let name = |id: &Uuid| state.items.get(id).map(|held| plain(&held.name));
        Question {
            agent: self.login.name().into(),
            items: request.items.clone(),
            names: request.items.iter().filter_map(name).collect(),
            purpose: plain(&request.purpose),
            command: plain(&request.command),
            change: request.change,
            plan: request.plan,
            passkey: request.passkey.is_some(),
        }
    }

    fn take(&self, state: &mut State, items: Vec<SharedItem>) -> Result<()> {
        let old = std::mem::take(&mut state.items);
        let total = items.len();
        let shared: HashSet<_> = items.iter().map(|one| one.item).collect();
        state.items = items
            .into_iter()
            .filter_map(|shared| {
                let id = shared.item;
                let known = old.get(&id).filter(|held| held.shared == shared);
                let held = match known {
                    Some(held) => held.clone(),
                    None => Arc::new(self.hold(shared)?),
                };
                Some((id, held))
            })
            .collect();
        state.damaged = total - state.items.len();
        // An item that is shared again later is not allowed by an old yes.
        self.narrow_plans(state, |id| shared.contains(id))
    }

    fn hold(&self, shared: SharedItem) -> Option<Held> {
        let mut item = self.login.open(&shared).ok()?;
        let rules = std::mem::take(&mut item.rules);
        // Not even an agent logs in there.
        item.urls.retain(|url| rules.get(url) != Some(&Rule::Never));
        let fields = Field::filled(&item);
        let username = Field::Username.of(&item).unwrap_or_default().into();
        let passkeys = passkeys(&item);
        let passkeys = passkeys.iter().map(|one| one.rp_id.clone()).collect();
        Some(Held {
            shared,
            name: item.name,
            username,
            urls: item.urls,
            fields,
            passkeys,
        })
    }

    fn usable(&self) -> Vec<Arc<Held>> {
        let time = now() as i64;
        lock(&self.state)
            .items
            .values()
            .filter(|held| held.shared.expires.is_none_or(|end| end > time))
            .cloned()
            .collect()
    }

    fn pick(&self, wanted: &str) -> Result<Arc<Held>> {
        let find = || {
            pick(wanted, self.usable(), |held| {
                (held.shared.item, held.name.clone())
            })
        };
        if let Some(held) = find()? {
            return Ok(held);
        }
        // It may have been shared a moment ago.
        self.refresh(1)?;
        find()?.ok_or_else(|| {
            format!("nothing named \"{wanted}\" is shared with this agent. Try: hv find").into()
        })
    }

    fn find(&self, query: &str, skip: usize, limit: usize) -> Found {
        let words: Vec<_> = query.split_whitespace().map(str::to_lowercase).collect();
        let items = self.usable();
        let mut names: HashMap<String, usize> = HashMap::new();
        for held in &items {
            *names.entry(held.name.to_lowercase()).or_default() += 1;
        }
        let mut found: Vec<_> = items
            .into_iter()
            .filter(|held| {
                let text = [&held.name, &held.username, &held.urls.join(" ")]
                    .map(|text| text.to_lowercase())
                    .join("\n");
                words.iter().all(|word| text.contains(word))
            })
            .collect();
        found.sort_by_cached_key(|held| (held.name.to_lowercase(), held.shared.item));
        let total = found.len();
        let items = found
            .into_iter()
            .skip(skip)
            .take(limit)
            .map(|held| {
                let simple = !held.name.is_empty()
                    && names[&held.name.to_lowercase()] == 1
                    && held
                        .name
                        .chars()
                        .all(|c| c.is_alphanumeric() || "-_.@+".contains(c));
                let reference = match simple {
                    true => held.name.clone(),
                    false => held.shared.item.to_string(),
                };
                let asks = !self
                    .needs_approval(&[held.shared.item], What::Use)
                    .is_empty();
                held.found(Uuid::nil(), reference, asks)
            })
            .collect();
        Found {
            items,
            total,
            damaged: lock(&self.state).damaged,
        }
    }

    fn is_logging_in(&self, id: Uuid) -> bool {
        let state = lock(&self.state);
        state.logins.get(&id).is_some_and(|until| *until > now())
    }

    /// The owner allowed the whole login, so its code needs no second yes.
    fn take_logins(&self, ids: &[Uuid]) -> Result<HashSet<Uuid>> {
        let mut state = lock(&self.state);
        let time = now();
        let taken = ids
            .iter()
            .filter(|id| state.logins.remove(id).is_some_and(|until| until > time));
        match taken.count() == ids.len() {
            true => Ok(ids.iter().copied().collect()),
            false => Err("no login with this item has begun in the last minutes".into()),
        }
    }

    /// Keeps what the owner allowed for longer than once.
    fn keep_plan(&self, plan: SavedPlan) -> Result<()> {
        let mut state = lock(&self.state);
        state.plans.retain(|one| one.plan.holds(now()));
        state.plans.push(plan);
        self.home.save_plans(self.login.account, &state.plans)
    }

    /// Ends the plans for all items but those that go on.
    fn narrow_plans(&self, state: &mut State, goes_on: impl Fn(&Uuid) -> bool) -> Result<()> {
        match narrow(&mut state.plans, goes_on) {
            true => self.home.save_plans(self.login.account, &state.plans),
            false => Ok(()),
        }
    }

    fn needs_approval(&self, ids: &[Uuid], what: What) -> HashSet<Uuid> {
        let state = lock(&self.state);
        let time = now();
        // Sharing with --auto does not cover a change that an agent elsewhere
        // makes, and neither does a yes to a look.
        let change = what == What::Change;
        let auto = |id: &Uuid| {
            let held = state.items.get(id);
            !change && held.is_some_and(|held| held.shared.usage == Use::Auto)
        };
        let planned = |id: &Uuid| {
            let mut plans = state.plans.iter().map(|one| &one.plan);
            plans.any(|plan| {
                plan.holds(time) && plan.items.contains(id) && (plan.changes || !change)
            })
        };
        ids.iter()
            .copied()
            .filter(|id| !auto(id) && !planned(id))
            .collect()
    }

    /// Opens an item for use. `approved` are those the owner just allowed.
    fn open(&self, id: Uuid, approved: &HashSet<Uuid>) -> Result<(Arc<Held>, Item)> {
        let held = self
            .usable()
            .into_iter()
            .find(|held| held.shared.item == id)
            .ok_or("the owner took the item back")?;
        if !approved.contains(&id) && !self.needs_approval(&[id], What::Use).is_empty() {
            return Err("the owner now wants to approve this item. Try again".into());
        }
        let item = self.login.open(&held.shared)?;
        Ok((held, item))
    }
}

/// A thread that crashed must not take the broker down with it.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_is_fresh_and_never_handed_out_twice() {
        assert_eq!(next_step(60, 30, None), 2);
        assert_eq!(next_step(84, 30, None), 2);
        assert_eq!(next_step(85, 30, None), 3);
        assert_eq!(next_step(61, 30, Some(2)), 3);
        assert_eq!(next_step(61, 30, Some(5)), 6);
        assert_eq!(next_step(300, 30, Some(5)), 10);
        assert_eq!(next_step(7, 1, None), 7);
    }
}
