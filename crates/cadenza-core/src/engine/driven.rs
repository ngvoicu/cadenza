//! A session that another program drives: it begins only as its policy has it, and what happens in
//! it is told.

use std::collections::{BTreeMap, VecDeque};
use std::num::NonZeroU32;
use std::time::Duration;

use cadenza_osc7501::Kind;
use serde_json::{Map, Value as Json};

use crate::agent::{Askable, Build, Can, Command, Effect, Ending, Permission, SessionId, SignIn, Update};
use crate::config::{AgentProfile, Checked, McpServer, ServerAt};
use crate::form::Form;
use crate::policy::{self, Applied, Fixed, Need, OnDisconnect, Part, Policy, PromptMode, Source, SystemPrompt, To};
use crate::profile::{self, Native};
use crate::settings::{self, About, Setting, SettingId};
use crate::text;
use crate::tool::ToolCall;

use super::{By, Engine, Set};

/// What another program wants of a session it starts.
pub struct Wants {
    /// Which agent it is for, by the name it is known here.
    pub agent: String,
    pub policy: Policy,
    /// How that agent was told of the policy besides the protocol.
    pub native: Native,
    /// The same, where it takes the system prompt by the protocol. It has to know before it is
    /// started, and only then says what it takes. None where nothing would be another.
    pub by_protocol: Option<ByProtocol>,
    /// What was found to work on this computer, of this agent.
    pub checked: Vec<Checked>,
    /// The servers that are given by the program, and not by the person, by name.
    pub servers: Vec<String>,
    /// Whose a request is that the policy says nothing of.
    pub otherwise: To,
    pub made_with: Option<MadeWith>,
}

pub struct ByProtocol {
    pub native: Native,
    /// How it is started then, unless it is no other than it was.
    pub agent: Option<AgentProfile>,
}

/// What is said of the session to go on with.
pub struct MadeWith {
    /// The fingerprint of the policy it was made under.
    pub fingerprint: Option<String>,
    /// Whether it has to be the one of the policy now.
    pub need: Need,
}

/// What the program that drives the session wants of it, and how far that is.
pub struct Drive {
    wants: Wants,
    fingerprint: String,
    build: Build,
    /// What each part of the policy came to, so far.
    applied: Vec<Applied>,
    /// Any failure rules out approval. Only main-session failures of the host's servers go in the report.
    failed_servers: BTreeMap<String, Option<String>>,
    /// What is still to be set before the session begins.
    to_set: VecDeque<(About, Part, Fixed)>,
    /// What the settings are to stay, once they were so.
    kept: Vec<Kept>,
    /// The system prompt goes in the protocol's own field, and not in the agent's own way.
    prompt_by_protocol: bool,
    has_begun: bool,
    /// What is asked goes to the agent.
    pub(super) is_released: bool,
    /// What is only given, and the program that drives the session has seen to.
    accepted: Vec<Part>,
    pub(super) happened: Vec<Happening>,
}

struct Kept {
    about: About,
    part: Part,
    value: String,
    need: Need,
    /// What it was found to be instead, once that was told.
    drifted: Option<Option<String>>,
}

/// Something that happened, for the program that drives the session.
#[derive(Debug, Clone, PartialEq)]
pub enum Happening {
    /// The session is open, and set up as far as can be.
    Begun,
    /// It is not, and why. The parts of the policy it was for are said where it was for them.
    NotBegun(String, Vec<Applied>),
    TurnBegan {
        turn: u64,
        by: By,
        text: String,
    },
    TurnEnded {
        turn: u64,
        ending: Ending,
    },
    /// The agent told this, in this turn if one was under way.
    Told {
        session: SessionId,
        turn: Option<u64>,
        update: Update,
    },
    Asked(Request),
    /// A request is over: `by` answered it, or took it back.
    Closed {
        id: Option<u64>,
        by: By,
        outcome: Outcome,
    },
    /// What was to be set for the program under this number is so, or why it is not.
    Set(u64, Result<(), String>),
    /// The session is set up in another way than before.
    SettingsChanged,
    /// A setting that is to stay as it was is another now.
    Drifted {
        part: Part,
        wanted: String,
        found: Option<String>,
        is_held: bool,
    },
}

/// What a request came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The tool may run, or may not.
    Allowed,
    Refused,
    /// The form is filled in, or one was chosen whose effect the agent does not say.
    Answered,
    /// The form is not filled in, or nobody signs in.
    Declined,
    SignedIn,
    /// The way that was tried did not sign in. It is asked anew.
    Failed,
    /// The agent was given no answer, and needs none.
    Cancelled,
}

impl Outcome {
    pub(super) fn of(effect: Effect) -> Self {
        match effect {
            Effect::AllowOnce | Effect::AllowAlways => Self::Allowed,
            Effect::RejectOnce | Effect::RejectAlways => Self::Refused,
            Effect::Unknown => Self::Answered,
        }
    }
}

/// What becomes of a session once the program that drives it is gone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostLeft {
    /// It ends too.
    Ends,
    /// The person goes on with it.
    GoesOn,
    /// It is for that program when it comes back in this time, and otherwise ends.
    Waits(Duration),
}

/// Something the agent waits for an answer to.
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    /// Its number; none for signing in.
    pub id: Option<u64>,
    pub to: To,
    pub session: Option<SessionId>,
    pub title: String,
    pub what: Requested,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Requested {
    Permission { call: Option<Box<ToolCall>>, options: Vec<Permission> },
    Form { message: String, form: Form },
    SignIn { why: String, ways: Vec<SignIn> },
}

impl Drive {
    pub fn new(wants: Wants) -> Self {
        let fixed = wants.policy.fixed().into_iter();
        Self {
            to_set: fixed.filter_map(|(about, part, fixed)| Some((about, part, fixed?.clone()))).collect(),
            fingerprint: wants.policy.fingerprint(&wants.agent),
            wants,
            build: Build::default(),
            applied: Vec::new(),
            failed_servers: BTreeMap::new(),
            kept: Vec::new(),
            prompt_by_protocol: false,
            has_begun: false,
            is_released: false,
            accepted: Vec::new(),
            happened: Vec::new(),
        }
    }

    pub fn build(&self) -> &Build {
        &self.build
    }

    /// What tells the agent's own way that it is told of the policy, where it has one.
    pub fn way(&self) -> Option<String> {
        profile::way(&self.wants.agent)
    }

    pub fn applied(&self) -> &[Applied] {
        &self.applied
    }

    /// What says later that a session was made under this policy.
    pub fn fingerprint(&self) -> &str {
        &self.fingerprint
    }

    /// The system prompt the agent is given by the protocol.
    pub(super) fn system_prompt(&self) -> Option<SystemPrompt> {
        self.prompt_by_protocol.then(|| self.wants.policy.system_prompt.clone()).flatten()
    }

    /// What goes along when a session is opened.
    pub(super) fn meta(&self) -> Map<String, Json> {
        self.wants.native.meta.clone()
    }

    /// Whether the tool of `call` is not one of those there are to be, which the agent offers even so.
    pub(super) fn refuses(&self, call: &ToolCall) -> bool {
        self.wants.native.is_unlisted(call)
    }

    /// Whether the tool of `call` is one to approve, and that is certain: the agent says whose it is, and
    /// just one of the `options` lets it run once. Another may do more, as when Qwen changes its mode with it.
    /// None is while the session is held, as then it is not as the host has let it go on.
    pub(super) fn approves(&self, call: &ToolCall, options: &[Permission]) -> bool {
        let Some((server, name)) = call.of_server() else { return false };
        let Some(approve) = &self.wants.policy.approve else { return false };
        let is_vouched_for = |applied: &Applied| match applied.source {
            Source::Profile | Source::Expected => true,
            Source::Given => self.accepted.contains(&Part::Approve),
            _ => false,
        };
        let is_certain = self.applied.iter().any(|it| it.part == Part::Approve && is_vouched_for(it));
        let is_named = approve.tools.get(server).is_some_and(|names| names.iter().any(|it| it == name));
        let once = options.iter().filter(|option| option.effect == Effect::AllowOnce);
        self.is_released && is_certain && is_named && !self.failed_servers.contains_key(server) && once.count() == 1
    }

    pub(super) fn allows(&self, command: &str) -> bool {
        self.wants
            .policy
            .commands
            .as_ref()
            .is_none_or(|commands| commands.allow.iter().any(|allowed| allowed == command))
    }

    /// Whether an answer of this effect is there for whoever a request is `to`. One that is for good
    /// an agent may write into the project or the person's own settings, so that it is the person's
    /// alone to give; and a tool that is to be asked for is asked for each time.
    pub(super) fn offers(&self, effect: Effect, to: To) -> bool {
        match effect {
            Effect::AllowOnce | Effect::RejectOnce => true,
            Effect::AllowAlways => to == To::Terminal && self.wants.policy.tools.is_none(),
            Effect::RejectAlways | Effect::Unknown => to == To::Terminal,
        }
    }

    pub(super) fn whose(&self, kind: Kind) -> To {
        let said = match kind {
            Kind::Permission => self.wants.policy.permissions(),
            Kind::Question => self.wants.policy.requests.forms,
            Kind::Auth => self.wants.policy.requests.sign_in,
        };
        said.unwrap_or(self.wants.otherwise)
    }

    /// How long a request waits for the program that drives the session. None is for good.
    pub fn patience(&self) -> Option<Duration> {
        self.wants.policy.requests.timeout.map(seconds)
    }

    /// What the agent may ask for: only what there is someone to do. A command signs in the person who
    /// has the terminal, and no program.
    pub fn askable(&self) -> Askable {
        Askable {
            forms: self.whose(Kind::Question) != To::Refuse,
            sign_in_commands: self.whose(Kind::Auth) == To::Terminal,
        }
    }

    fn came_to(&mut self, part: Part, need: Need, source: Source, why: impl Into<String>) {
        self.applied.push(Applied { part, need, source, why: why.into() });
    }

    /// Whether the agent names itself as the one its own way was tried with. Where that gave no name,
    /// any goes.
    fn is_same_program(&self) -> bool {
        let (name, _) = self.wants.native.tested;
        name.is_empty() || self.build.name == name
    }

    /// Whether the agent is one that its own way was tried with before this was built.
    fn is_tested(&self) -> bool {
        let (_, versions) = self.wants.native.tested;
        self.is_same_program() && versions.contains(&&*self.build.version)
    }

    fn version_note(&self) -> String {
        let (name, versions) = self.wants.native.tested;
        let Build { name: told, version: runs } = &self.build;
        let runs = if runs.is_empty() { "of a version that it does not give" } else { runs };
        let [known, running] = [format!("{name} {}", versions.join(" and ")), format!("{told} {runs}")];
        format!("known to work in {}, and this is {}", known.trim(), running.trim())
    }

    /// How far the agent's own way is known to do `part`, when it is what sees to it. What failed on
    /// this computer counts for more than any announcement or table.
    fn by_native(&self, part: Part, need: Need, extensions: &[&str]) -> Option<(Source, String)> {
        let remark = self.wants.native.remark(part)?;
        // Where there is a list of tools, that is what turns off all the others.
        let is_by_list = matches!(part, Part::Off(_)) && self.wants.native.remark(Part::Tools).is_some();
        let tried = if is_by_list { Part::Tools } else { part };
        let mut outcomes = self.wants.checked.iter().filter_map(|it| it.outcome(&self.build, tried));
        if let Some(seen) = outcomes.clone().find_map(Result::err) {
            let why = format!("a check of this version on this computer failed: {seen}");
            return Some((Source::None, why));
        }
        if self.wants.native.extension(tried).is_some_and(|extension| extensions.contains(&extension)) {
            return Some((Source::Agent, remark.to_owned()));
        }
        let is_unsure = self.wants.native.unsure.contains(&part);
        if self.is_tested() || outcomes.next().is_some() {
            let source = if is_unsure { Source::Given } else { Source::Profile };
            return Some((source, remark.to_owned()));
        }
        let note = self.version_note();
        if !self.is_same_program() || is_older(&self.build.version, self.wants.native.tested.1) {
            // It is told of what is only preferred even so.
            return Some((if need == Need::Required { Source::None } else { Source::Given }, note));
        }
        let source = if is_unsure { Source::Given } else { Source::Expected };
        let why = if remark.is_empty() { note } else { format!("{note}; {remark}") };
        Some((source, why))
    }

    /// Whether the agent says that it takes the system prompt there is to be.
    fn is_prompt_taken(&self, can: Can) -> bool {
        self.wants.policy.system_prompt.as_ref().is_some_and(|prompt| match prompt.mode {
            PromptMode::Append => can.be_told,
            PromptMode::Override => can.be_told_anew,
        })
    }

    /// How far the session to go on with is known to have been made under this policy. None when it is
    /// a new one, or when there is nothing in it that this policy or the one before could leave.
    fn made_alike(&self) -> Option<(Need, Source, &'static str)> {
        let MadeWith { fingerprint, need } = self.wants.made_with.as_ref()?;
        let shapes = self.wants.policy.shapes_a_session();
        let (source, why) = match fingerprint {
            Some(fingerprint) if *fingerprint != self.fingerprint => {
                (Source::None, "it was made under another policy, and may still have in it what this leaves out")
            }
            _ if !shapes => return None,
            Some(_) => (Source::Given, "as its fingerprint has it"),
            None => (Source::None, "without a fingerprint nothing tells the policy it was made under"),
        };
        Some((*need, source, why))
    }

    fn unmet(&self) -> Vec<Applied> {
        self.applied.iter().filter(|applied| applied.is_unmet()).cloned().collect()
    }
}

fn seconds(count: NonZeroU32) -> Duration {
    Duration::from_secs(count.get().into())
}

/// Whether the version that `runs` is older than all that were `tested`, by its numbers. One that has none
/// is not taken for older.
fn is_older(runs: &str, tested: &[&str]) -> bool {
    let numbers = |version: &str| {
        let release = version.trim_start_matches('v').split(['-', '+']).next()?;
        release.split('.').map(|part| part.parse().ok()).collect::<Option<Vec<u64>>>()
    };
    let oldest = tested.iter().filter_map(|version| numbers(version)).min();
    numbers(runs).zip(oldest).is_some_and(|(runs, oldest)| runs < oldest)
}

/// The value that `about` has now, by the agent's own name for it.
fn current(engine: &Engine, about: About) -> Option<String> {
    settings::of(&engine.settings, about)?.value()
}

impl Engine {
    /// Tells the program that drives the session, if one does.
    pub(super) fn happened(&mut self, what: impl FnOnce() -> Happening) {
        if let Some(drive) = &mut self.drive {
            drive.happened.push(what());
        }
    }

    /// All that happened since this was last asked, in order.
    pub fn take_happened(&mut self) -> Vec<Happening> {
        self.drive.as_mut().map(|drive| std::mem::take(&mut drive.happened)).unwrap_or_default()
    }

    pub fn drive(&self) -> Option<&Drive> {
        self.drive.as_ref()
    }

    /// Sees what the policy comes to with the agent there is, before a session is opened. False
    /// when it cannot come to what it has to, or when the agent is started again first.
    pub(super) fn take_stock(&mut self, build: Build, extensions: &[&str]) -> bool {
        let (can, name) = (self.can, self.name.clone());
        let Some(drive) = &mut self.drive else { return true };
        drive.build = build;
        let is_taken = drive.is_prompt_taken(can);
        // A session goes on in the way it was made: it may not take by the protocol what it had otherwise.
        let made_with = drive.wants.made_with.as_ref().and_then(|made| made.fingerprint.as_ref());
        let is_made_otherwise = made_with == Some(&drive.fingerprint);
        if is_taken
            && !is_made_otherwise
            && let Some(ByProtocol { native, agent }) = drive.wants.by_protocol.take()
        {
            // By the protocol alone, and not in the agent's own way too.
            drive.wants.native = native;
            drive.fingerprint = policy::fingerprint(&format!("{} by the protocol", drive.fingerprint));
            if let Some(agent) = agent {
                self.send(Command::StartAgain(agent));
                return false;
            }
        }
        let policy = drive.wants.policy.clone();
        let made_alike = drive.made_alike();
        let is_of_another = made_alike.is_some_and(|(_, source, _)| source == Source::None);
        if let Some((need, source, why)) = made_alike {
            drive.came_to(Part::Session, need, source, why);
        }

        if let Some(prompt) = &policy.system_prompt {
            let mode = if prompt.mode == PromptMode::Append { "beside its own" } else { "in place of its own" };
            let (source, why) = match drive.by_native(Part::SystemPrompt, prompt.need, extensions) {
                Some((source, _)) if source != Source::None && drive.wants.native.keeps_prompt && is_of_another => {
                    (Source::None, format!("{name} goes on with the one that the session was made with"))
                }
                Some(outcome) => outcome,
                None if is_taken && is_of_another => {
                    (Source::None, format!("{name} goes on with the one that the session was made with"))
                }
                None if is_taken => {
                    drive.prompt_by_protocol = true;
                    (Source::Agent, drive.wants.native.aside.to_owned())
                }
                None => (Source::None, format!("{name} takes no system prompt {mode}")),
            };
            drive.came_to(Part::SystemPrompt, prompt.need, source, why);
        }
        let inherit = policy.inherit;
        let left_out = |is_kept: bool, need: Need| (!is_kept).then_some(need);
        let functions = policy.turn_off.iter();
        let functions =
            functions.map(|(function, need)| (Part::Off(*function), Some(*need), "be made to go without it"));
        for (part, need, what) in [
            (Part::Tools, policy.tools.as_ref().map(|tools| tools.need), "be kept to a list of tools"),
            (Part::Approve, policy.approve.as_ref().map(|approve| approve.need), "be known to say whose a tool is"),
            (
                Part::Settings,
                inherit.and_then(|it| left_out(it.settings, it.need)),
                "be started without the person's own settings for it",
            ),
            (
                Part::Project,
                inherit.and_then(|it| left_out(it.project, it.need)),
                "be started without the settings and rules in the project",
            ),
        ]
        .into_iter()
        .chain(functions)
        {
            let Some(need) = need else { continue };
            let unknown = || {
                let hindrance = drive.wants.native.hindrance(part).map(str::to_owned);
                let why = hindrance.unwrap_or_else(|| format!("{name} cannot {what} by any way that is known here"));
                (Source::None, why)
            };
            let (source, why) = drive.by_native(part, need, extensions).unwrap_or_else(unknown);
            drive.came_to(part, need, source, why);
        }
        if policy.commands.is_some() {
            drive.came_to(Part::Commands, Need::Required, Source::Cadenza, "");
        }
        if let Some(need) = inherit.and_then(|it| left_out(it.servers, it.need)) {
            drive.came_to(Part::OwnServers, need, Source::Cadenza, "");
        }
        if !drive.wants.servers.is_empty() {
            let is_far = |server: &&McpServer| {
                matches!(server.at, ServerAt::Address { .. }) && drive.wants.servers.contains(&server.name)
            };
            let given = profile::server_check(&drive.wants.agent);
            let (source, why) = match (self.servers.iter().find(is_far), drive.wants.native.far) {
                (Some(far), _) if !can.reach => {
                    (Source::None, format!("{name} cannot use {}: it takes no server by address", far.name))
                }
                (Some(_), limit) if !limit.is_empty() => (Source::Given, format!("{given}; {limit}")),
                _ => (Source::Given, given.to_owned()),
            };
            drive.came_to(Part::Servers, Need::Required, source, why);
        }
        self.meets_all()
    }

    /// Whether the session is to be asked for again, without the system prompt. An agent that does not
    /// take one opens no session, whatever it said before; and this one may begin without it.
    pub(super) fn goes_without_prompt(&mut self, why: &str) -> bool {
        let Some(drive) = self.drive.as_mut().filter(|drive| drive.prompt_by_protocol) else { return false };
        let is_preferred =
            |applied: &&mut Applied| applied.part == Part::SystemPrompt && applied.need == Need::Preferred;
        let Some(prompt) = drive.applied.iter_mut().find(is_preferred) else { return false };
        drive.prompt_by_protocol = false;
        (prompt.source, prompt.why) = (Source::None, format!("the agent opened no session with it: {why}"));
        true
    }

    pub(super) fn server_failed(&mut self, server: String, why: String, main: bool) {
        let Some(drive) = &mut self.drive else { return };
        let report = main && drive.wants.servers.contains(&server);
        let reason = drive.failed_servers.entry(server).or_default();
        if !report {
            return;
        }
        *reason = Some(why);
        let Some(applied) = drive.applied.iter_mut().find(|it| it.part == Part::Servers) else { return };
        applied.source = Source::None;
        let reasons = drive
            .failed_servers
            .iter()
            .filter_map(|(name, why)| why.as_ref().map(|why| format!("{name}: {why}")))
            .collect::<Vec<_>>();
        applied.why = reasons.join("; ");
        if !drive.has_begun {
            self.meets_all();
        }
    }

    /// Goes on with what is to be set, now that the session is open, and then says that it begins.
    pub(super) fn set_up(&mut self) {
        let Some(drive) = &mut self.drive else { return };
        if let Some(own) = drive.wants.native.own
            && !self.settings.iter().any(|setting| setting.is_at(own))
        {
            for applied in &mut drive.applied {
                // Whose a tool is it says by itself, and is not told to.
                if applied.part != Part::Approve && drive.wants.native.remark(applied.part).is_some() {
                    applied.source = Source::None;
                    "the agent did not take in what it was started with".clone_into(&mut applied.why);
                }
            }
        }
        while let Some((about, part, fixed)) = self.drive.as_mut().and_then(|drive| drive.to_set.pop_front()) {
            let Some(setting) = settings::of(&self.settings, about) else {
                self.came_to(about, part, &fixed, Err("the agent has no such setting".to_owned()));
                continue;
            };
            let Some(choice) = setting.choice(&fixed.value) else {
                let all: Vec<_> = setting.choices.iter().map(|choice| choice.value.to_string()).collect();
                let why = format!("the agent has no \"{}\", but {}", fixed.value, all.join(", "));
                self.came_to(about, part, &fixed, Err(why));
                continue;
            };
            if choice.is_current {
                self.came_to(about, part, &fixed, Ok(()));
                continue;
            }
            let (id, value) = (setting.id.clone(), choice.value.clone());
            // Its answer goes on from here.
            if let Some(drive) = &mut self.drive {
                drive.to_set.push_front((about, part, fixed));
            }
            if let Err(why) = self.set(By::Policy, id, value) {
                self.not_begun(&why.said);
            }
            return;
        }
        self.look_again();
        if self.meets_all()
            && let Some(drive) = &mut self.drive
        {
            drive.has_begun = true;
            drive.happened.push(Happening::Begun);
        }
    }

    /// Sees that what was set first is so still: one setting may change another.
    fn look_again(&mut self) {
        let found = [About::Mode, About::Model, About::Effort].map(|about| current(self, about));
        let Some(drive) = &mut self.drive else { return };
        for ((_, part, fixed), found) in drive.wants.policy.fixed().into_iter().zip(found) {
            let is_it = |applied: &&mut Applied| applied.part == part && applied.source == Source::Agent;
            if let (Some(fixed), Some(applied)) = (fixed, drive.applied.iter_mut().find(is_it))
                && found.as_ref() != Some(&fixed.value)
            {
                (applied.source, applied.why) = (Source::None, "it did not stay so once the rest was set".to_owned());
            }
        }
    }

    /// Whether all that has to be so is. When not, the session does not begin.
    fn meets_all(&mut self) -> bool {
        let unmet = self.drive.as_ref().map(Drive::unmet).unwrap_or_default();
        let is_met = unmet.is_empty();
        if !is_met {
            let words: Vec<_> = unmet.iter().map(|it| format!("{}: {}", it.part.name(), it.why)).collect();
            self.happened(|| Happening::NotBegun(words.join("; "), unmet));
        }
        is_met
    }

    fn came_to(&mut self, about: About, part: Part, fixed: &Fixed, outcome: Result<(), String>) {
        let Some(drive) = &mut self.drive else { return };
        match outcome {
            Ok(()) => {
                drive.came_to(part, fixed.need, Source::Agent, "");
                if fixed.locked {
                    let value = fixed.value.clone();
                    drive.kept.push(Kept { about, part, value, need: fixed.need, drifted: None });
                }
            }
            Err(why) => drive.came_to(part, fixed.need, Source::None, why),
        }
    }

    /// Takes in what became of what was to be set.
    pub(super) fn configured(&mut self, id: u64, set: Option<Set>, outcome: Result<Vec<Setting>, String>) {
        let is_of_mode = set.as_ref().is_some_and(|set| self.about(&set.setting) == Some(About::Mode));
        let is_set = match outcome {
            Ok(settings) => {
                self.settings = settings;
                self.notice = None;
                Ok(())
            }
            Err(why) => {
                self.notify(text::line(&why));
                Err(why)
            }
        };
        if let Some(set) = set.as_ref().filter(|_| is_of_mode) {
            self.mode_came_to(&set.value, is_set.clone());
        }
        match set {
            Some(Set { by: By::Policy, .. }) => return self.go_on_setting_up(is_set),
            Some(Set { by: By::Host, setting, value }) => {
                let about = self.about(&setting);
                if let (Ok(()), Some(drive)) = (&is_set, &mut self.drive) {
                    for kept in drive.kept.iter_mut().filter(|kept| Some(kept.about) == about) {
                        (kept.value, kept.drifted) = (value.to_string(), None);
                    }
                }
                self.happened(|| Happening::Set(id, is_set.clone()));
            }
            _ => {}
        }
        if is_set.is_ok() {
            self.settings_changed();
        }
    }

    /// Takes in what became of the first that is to be set, and goes on with the next.
    fn go_on_setting_up(&mut self, is_set: Result<(), String>) {
        if let Some((about, part, fixed)) = self.drive.as_mut().and_then(|drive| drive.to_set.pop_front()) {
            let outcome = is_set.and_then(|()| match current(self, about) {
                Some(found) if found == fixed.value => Ok(()),
                Some(found) => Err(format!("the agent made it \"{found}\" instead")),
                None => Err("the agent does not say what it is now".to_owned()),
            });
            self.came_to(about, part, &fixed, outcome);
        }
        self.set_up();
    }

    fn about(&self, setting: &SettingId) -> Option<About> {
        self.settings.iter().find(|known| known.id == *setting).map(|known| known.about)
    }

    /// The agent has told how the session is set up: what is to stay as it was is looked at.
    pub(super) fn settings_changed(&mut self) {
        if !self.drive.as_ref().is_some_and(|drive| drive.has_begun) {
            return;
        }
        self.happened(|| Happening::SettingsChanged);
        let is_being_set = |about: About| {
            let known = settings::of(&self.settings, about);
            known.is_some_and(|setting| self.sets.values().any(|set| set.setting == setting.id))
        };
        let found =
            [About::Mode, About::Model, About::Effort].map(|about| (about, is_being_set(about), current(self, about)));
        let Some(drive) = &mut self.drive else { return };
        let mut is_stopped = false;
        for (about, _, found) in found.into_iter().filter(|(_, is_being_set, _)| !is_being_set) {
            for kept in drive.kept.iter_mut().filter(|kept| kept.about == about) {
                let drifted = (found.as_ref() != Some(&kept.value)).then(|| found.clone());
                if drifted.is_some() && kept.drifted != drifted {
                    let is_held = kept.need == Need::Required;
                    is_stopped |= is_held;
                    let (part, wanted, found) = (kept.part, kept.value.clone(), found.clone());
                    drive.happened.push(Happening::Drifted { part, wanted, found, is_held });
                }
                kept.drifted = drifted;
            }
        }
        if is_stopped {
            drive.is_released = false;
            self.cancel(By::Policy);
        }
    }

    pub(super) fn is_locked(&self, setting: &SettingId) -> bool {
        let known = self.settings.iter().find(|known| known.id == *setting);
        let (Some(drive), Some(setting)) = (&self.drive, known) else { return false };
        let is_own = drive.wants.native.own.is_some_and(|own| setting.is_at(own));
        let mut fixed = drive.wants.policy.fixed().into_iter();
        is_own || fixed.any(|(about, _, to)| about == setting.about && to.is_some_and(|to| to.locked))
    }

    /// Lets what is asked go to the agent. What is only given has to be among `accepted`: whoever
    /// drives the session has seen to it. When not, what is in the way.
    pub fn release(&mut self, accepted: &[Part]) -> Result<(), Vec<Applied>> {
        let Some(drive) = &mut self.drive else { return Ok(()) };
        let is_open = |applied: &&Applied| {
            applied.is_unmet()
                || (applied.need == Need::Required
                    && applied.source == Source::Given
                    && !accepted.contains(&applied.part))
        };
        let mut unmet: Vec<Applied> = drive.applied.iter().filter(is_open).cloned().collect();
        for kept in drive.kept.iter().filter(|kept| kept.need == Need::Required) {
            if let Some(found) = &kept.drifted {
                let found = found.as_deref().unwrap_or("nothing the agent says");
                let why = format!("it is {found} now, and not {}", kept.value);
                unmet.push(Applied { part: kept.part, need: kept.need, source: Source::None, why });
            }
        }
        drive.is_released = unmet.is_empty();
        accepted.clone_into(&mut drive.accepted);
        if unmet.is_empty() { Ok(()) } else { Err(unmet) }
    }

    /// It has begun, and the program that drives the session has been told so.
    pub fn has_begun(&self) -> bool {
        self.drive.as_ref().is_none_or(|drive| drive.has_begun)
    }

    /// The session does not begin, unless it has already.
    pub(super) fn not_begun(&mut self, why: &str) {
        if !self.has_begun() {
            self.happened(|| Happening::NotBegun(why.to_owned(), Vec::new()));
        }
    }

    /// The program that drives the session is gone.
    pub fn host_left(&mut self) -> HostLeft {
        let Some(drive) = &mut self.drive else { return HostLeft::GoesOn };
        match drive.wants.policy.on_disconnect {
            OnDisconnect::Wait(count) if drive.has_begun => {
                // The work under way goes on. Whoever comes back has to let anything else be asked anew.
                drive.is_released = false;
                return HostLeft::Waits(seconds(count));
            }
            OnDisconnect::Refuse if drive.is_released => {}
            OnDisconnect::End | OnDisconnect::Refuse | OnDisconnect::Wait(_) => return HostLeft::Ends,
        }
        // Nobody is left who answers for them.
        drive.wants.policy.approve = None;
        let requests = &mut drive.wants.policy.requests;
        for route in [&mut requests.permissions, &mut requests.forms, &mut requests.sign_in] {
            let to = route.unwrap_or(drive.wants.otherwise);
            *route = Some(if to == To::Host { To::Refuse } else { to });
        }
        self.refuse_for_host();
        HostLeft::GoesOn
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{self, TryRecvError};

    use serde_json::json;

    use super::super::tests::{ALL, Told, permission, permission_or, root, why};
    use super::super::{HostAnswer, Reason, Unanswered};
    use crate::policy::Function;

    use super::*;
    use crate::agent::{Answer, Ask, Asked, Can, Command, Event, Terms};
    use crate::form::{Content, Field, Holds, Input, Value as Filled};
    use crate::key::Key;
    use crate::settings::{Choice, Value};
    use crate::tool::{Origin, Tool};

    /// Of a policy written as the program writes it, that goes to the program where it says nothing.
    fn wants(policy: serde_json::Value) -> Wants {
        Wants {
            agent: "fake".to_owned(),
            policy: serde_json::from_value(policy).unwrap(),
            native: Native::default(),
            by_protocol: None,
            checked: Vec::new(),
            servers: Vec::new(),
            otherwise: To::Host,
            made_with: None,
        }
    }

    fn engine(wants: Wants, servers: Vec<McpServer>) -> (Engine, Told) {
        let told = Told::default();
        (Engine::new("fake".to_owned(), servers, None, told.clone()).driven(Drive::new(wants)), told)
    }

    fn connected(can: Can) -> Event {
        let build = Build { name: "Fake".to_owned(), version: "1".to_owned() };
        let sign_ins = vec![SignIn { id: "browser".into(), name: "A browser".to_owned(), command: None }];
        Event::Connected { sign_ins, can, build, extensions: Vec::new() }
    }

    /// The model "a" or "b", as `model` has it, and the effort and the mode that there are.
    fn settings(model: &str, effort: &str) -> Vec<Setting> {
        let setting = |about: About, id: &str, all: &[&str], current: &str| {
            let choice = |name: &&str| Choice {
                value: Value::Named((*name).to_owned()),
                name: name.to_uppercase(),
                detail: String::new(),
                is_current: *name == current,
            };
            Setting { id: id.into(), name: id.to_owned(), about, choices: all.iter().map(choice).collect() }
        };
        vec![
            setting(About::Mode, "m", &["ask", "code"], "ask"),
            setting(About::Model, "llm", &["a", "b"], model),
            setting(About::Effort, "e", &["low", "high"], effort),
        ]
    }

    /// With the session "s" open and nothing in the way.
    fn released(policy: serde_json::Value) -> (Engine, Told) {
        let (mut engine, told) = engine(wants(policy), Vec::new());
        engine.hear(connected(ALL));
        engine.hear(Event::Opened("s".into(), settings("a", "low")));
        assert_eq!(engine.take_happened(), [Happening::Begun]);
        assert_eq!(engine.release(&[]), Ok(()));
        told.take();
        (engine, told)
    }

    fn sources(engine: &Engine) -> Vec<(Part, Source)> {
        let applied = engine.drive().map(Drive::applied).unwrap_or_default();
        applied.iter().map(|applied| (applied.part, applied.source)).collect()
    }

    /// Why it did not begin.
    fn not_begun(engine: &mut Engine) -> String {
        match engine.take_happened().pop() {
            Some(Happening::NotBegun(why, _)) => why,
            other => format!("{other:?}"),
        }
    }

    #[test]
    fn nothing_is_asked_of_the_agent_before_it_is_let() {
        let (mut engine, told) = engine(wants(json!({})), Vec::new());
        engine.hear(connected(ALL));
        engine.hear(Event::Opened("s".into(), Vec::new()));
        assert_eq!(told.take(), [Command::Open(None, Terms::default())]);
        for by in [By::Person, By::Host] {
            assert_eq!(engine.say(by, "Go", Vec::new()).unwrap_err().reason, Reason::Held);
        }
        assert_eq!((told.take(), engine.release(&[])), (vec![], Ok(())));

        let turn = engine.say(By::Host, "Go", Vec::new()).unwrap();
        assert_eq!(engine.say(By::Person, "Me too", Vec::new()).unwrap_err().reason, Reason::Working);
        engine.hear(Event::TurnEnded(Ending::Finished));
        let began = Happening::TurnBegan { turn, by: By::Host, text: "Go".to_owned() };
        let ended = Happening::TurnEnded { turn, ending: Ending::Finished };
        assert_eq!(engine.take_happened(), [Happening::Begun, began, ended]);
        assert_eq!(engine.transcript().entries().last().and_then(|entry| entry.of.as_deref()), Some("host"));

        assert!(engine.say(By::Person, "Me too", Vec::new()).unwrap() > turn);
        assert!(matches!(engine.take_happened()[..], [Happening::TurnBegan { by: By::Person, .. }]));
        engine.hear(Event::TurnEnded(Ending::Finished));
        assert_eq!(engine.open(None).unwrap_err().reason, Reason::Driven);
    }

    #[test]
    fn a_system_prompt_goes_to_an_agent_that_takes_it_and_no_other_is_started() {
        let of =
            |mode: &str, need: &str| wants(json!({"system_prompt": {"mode": mode, "text": "Be brief", "need": need}}));
        let appends = Can { be_told_anew: false, ..ALL };
        let (mut met, told) = engine(of("append", "required"), Vec::new());
        met.hear(connected(appends));
        let given = SystemPrompt { mode: PromptMode::Append, text: "Be brief".to_owned(), need: Need::Required };
        assert_eq!(told.take(), [Command::Open(None, Terms { system_prompt: Some(given), ..Terms::default() })]);
        assert_eq!(sources(&met), [(Part::SystemPrompt, Source::Agent)]);

        let (mut unmet, told) = engine(of("override", "required"), Vec::new());
        unmet.hear(connected(appends));
        assert_eq!(not_begun(&mut unmet), "system_prompt: fake takes no system prompt in place of its own");
        assert_eq!(told.take(), [], "no session is opened");

        let (mut preferred, told) = engine(of("override", "preferred"), Vec::new());
        preferred.hear(connected(appends));
        assert_eq!(told.take(), [Command::Open(None, Terms::default())]);
        preferred.hear(Event::Opened("s".into(), Vec::new()));
        assert_eq!((preferred.take_happened(), preferred.release(&[])), (vec![Happening::Begun], Ok(())));
        assert_eq!(sources(&preferred), [(Part::SystemPrompt, Source::None)]);
    }

    #[test]
    fn settings_are_made_so_one_after_the_other_and_looked_at() {
        let begin = |policy: serde_json::Value| {
            let (mut engine, told) = engine(wants(policy), Vec::new());
            engine.hear(connected(ALL));
            told.take();
            engine.hear(Event::Opened("s".into(), settings("a", "low")));
            (engine, told)
        };
        let id_of = |told: &Told, setting: &str| match &told.take()[..] {
            [Command::Set(id, _, it, _)] if it.to_string() == setting => *id,
            other => panic!("{other:?}"),
        };

        let (mut engine, told) = begin(json!({"model": {"value": "b"}, "mode": {"value": "ask"},
            "effort": {"value": "high", "need": "preferred"}}));
        let id = id_of(&told, "llm");
        // What the agent tells in between is of no account.
        engine.hear(Event::Update("s".into(), Update::Settings(settings("a", "high"))));
        engine.hear(Event::Configured(id, "s".into(), Ok(settings("b", "low"))));
        assert!(!engine.has_begun());
        let id = id_of(&told, "e");
        engine.hear(Event::Configured(id, "s".into(), Err("no such effort".to_owned())));
        assert_eq!(engine.take_happened().last(), Some(&Happening::Begun));
        let expected = [(Part::Mode, Source::Agent), (Part::Model, Source::Agent), (Part::Effort, Source::None)];
        assert_eq!(sources(&engine), expected);

        let (mut engine, _) = begin(json!({"model": {"value": "c"}}));
        assert_eq!(not_begun(&mut engine), "model: the agent has no \"c\", but a, b");
        let (mut engine, told) = begin(json!({"model": {"value": "b"}}));
        engine.hear(Event::Configured(id_of(&told, "llm"), "s".into(), Ok(settings("a", "low"))));
        assert_eq!(not_begun(&mut engine), "model: the agent made it \"a\" instead");

        // One that takes another back.
        let (mut engine, told) = begin(json!({"model": {"value": "b"}, "effort": {"value": "high"}}));
        engine.hear(Event::Configured(id_of(&told, "llm"), "s".into(), Ok(settings("b", "low"))));
        engine.hear(Event::Configured(id_of(&told, "e"), "s".into(), Ok(settings("a", "high"))));
        assert_eq!(not_begun(&mut engine), "model: it did not stay so once the rest was set");
    }

    #[test]
    fn a_setting_that_does_not_stay_as_it_was_stops_the_work() {
        let (mut engine, told) = released(json!({"model": {"value": "a", "locked": true},
            "effort": {"value": "low", "locked": true, "need": "preferred"}}));
        let to = |value: &str| Value::Named(value.to_owned());
        assert_eq!(engine.set(By::Person, "llm".into(), to("b")).unwrap_err().reason, Reason::Locked);
        assert!(engine.set(By::Person, "m".into(), to("code")).is_ok());
        told.take();

        engine.say(By::Host, "Go", Vec::new()).unwrap();
        engine.take_happened();
        engine.hear(Event::Update("s".into(), Update::Settings(settings("a", "high"))));
        let drifted = |part, wanted: &str, found: &str, is_held| Happening::Drifted {
            part,
            wanted: wanted.to_owned(),
            found: Some(found.to_owned()),
            is_held,
        };
        assert_eq!(engine.take_happened().last(), Some(&drifted(Part::Effort, "low", "high", false)));
        assert!(!told.take().contains(&Command::Cancel("s".into())), "it was only preferred");

        engine.hear(Event::Update("s".into(), Update::Settings(settings("b", "high"))));
        engine.hear(Event::Update("s".into(), Update::Settings(settings("b", "high"))));
        let happened = engine.take_happened();
        let of_model = drifted(Part::Model, "a", "b", true);
        assert_eq!(
            happened.iter().filter(|it| matches!(it, Happening::Drifted { .. })).collect::<Vec<_>>(),
            [&of_model]
        );
        assert_eq!(told.take(), [Command::Cancel("s".into())]);
        engine.hear(Event::TurnEnded(Ending::Cancelled));
        assert_eq!(engine.say(By::Host, "Go", Vec::new()).unwrap_err().reason, Reason::Held);
        assert_eq!(engine.release(&[]).unwrap_err()[0].why, "it is b now, and not a");

        // The program may change it, and what it is then is what it is to stay.
        let id = engine.set(By::Host, "llm".into(), to("b")).unwrap();
        engine.hear(Event::Configured(id, "s".into(), Ok(settings("b", "high"))));
        assert!(engine.take_happened().contains(&Happening::Set(id, Ok(()))));
        assert_eq!((engine.release(&[]), engine.say(By::Host, "Go", Vec::new()).is_ok()), (Ok(()), true));
    }

    #[test]
    fn a_request_is_answered_only_where_it_goes_and_once() {
        let (mut engine, _) = released(json!({"requests": {"permissions": "host", "forms": "terminal"}}));
        engine.say(By::Host, "Go", Vec::new()).unwrap();
        engine.take_happened();
        let (ask, answered) = permission(1, "s");
        engine.hear(ask);
        assert_eq!((engine.is_asking(), root(&engine)), (false, "blocked rm a".to_owned()));
        [Key::Down, Key::Confirm].into_iter().for_each(|key| engine.answer(key));
        assert!(!engine.leave_question());
        assert_eq!(answered.try_recv(), Err(TryRecvError::Empty), "not from the terminal");
        let invalid = engine.answer_for_host(Some(1), HostAnswer::Option("maybe".into()));
        assert_eq!(invalid, Err(Unanswered::Invalid("maybe: there is no such option".to_owned())));
        assert_eq!(engine.answer_for_host(Some(1), HostAnswer::Option("yes".into())), Ok(()));
        assert_eq!(engine.answer_for_host(Some(1), HostAnswer::Option("yes".into())), Err(Unanswered::Closed));
        assert_eq!(answered.try_recv(), Ok("yes".into()));

        let (sender, answered) = mpsc::channel();
        let field = Field::new("a", "A", true, Input::text(None, Holds::Text { least: 0, most: 9 }));
        let what = Asked::Question {
            session: Some("s".into()),
            message: "Which?".to_owned(),
            form: Some(Form::new(vec![field])),
            answer: Answer::new(move |answer| drop(sender.send(answer))),
        };
        engine.hear(Event::Ask(Ask { id: 2, what }));
        let filled = HostAnswer::Content([("a".to_owned(), json!("x"))].into_iter().collect());
        assert_eq!(engine.answer_for_host(Some(2), filled), Err(Unanswered::NotYours));
        engine.paste("y");
        [Key::Confirm, Key::Confirm].into_iter().for_each(|key| engine.answer(key));
        assert_eq!(answered.try_recv(), Ok(Some(Content::from([("a".to_owned(), Filled::Text("y".to_owned()))]))));

        let told: Vec<_> = engine
            .take_happened()
            .into_iter()
            .map(|it| match it {
                Happening::Asked(request) => (request.id, None, Some(request.to)),
                Happening::Closed { id, by, .. } => (id, Some(by), None),
                other => panic!("{other:?}"),
            })
            .collect();
        let expected = [
            (Some(1), None, Some(To::Host)),
            (Some(1), Some(By::Host), None),
            (Some(2), None, Some(To::Terminal)),
            (Some(2), Some(By::Person), None),
        ];
        assert_eq!(told, expected);
    }

    #[test]
    fn what_is_nobodys_to_allow_is_refused_in_the_agents_words() {
        let (mut engine, _) = released(json!({"tools": {"need": "preferred"}, "requests": {"sign_in": "refuse"}}));
        engine.say(By::Person, "Go", Vec::new()).unwrap();
        engine.take_happened();
        let (ask, answered) = permission(1, "s");
        engine.hear(ask);
        assert_eq!((answered.try_recv(), root(&engine)), (Ok("no".into()), "working".to_owned()));
        assert!(matches!(engine.take_happened()[..], [Happening::Asked(_), Happening::Closed { by: By::Policy, .. }]));

        engine.hear(Event::SignInNeeded("Expired".to_owned()));
        assert_eq!(root(&engine), "idle");
        assert_eq!(engine.answer_for_host(None, HostAnswer::Nothing), Err(Unanswered::Closed));
        let ending = Ending::Failed("Expired".to_owned());
        assert!(matches!(&engine.take_happened()[0], Happening::TurnEnded { ending: it, .. } if *it == ending));
    }

    fn of(server: &str) -> Origin {
        Origin::Server(server.to_owned())
    }

    /// The call that `permission` asks for.
    fn call_of(name: &str, origin: Origin) -> ToolCall {
        ToolCall { tool: Some(Tool { name: name.to_owned(), origin }), ..ToolCall::unknown("t".into()) }
    }

    #[test]
    fn a_tool_that_is_offered_and_not_to_be_is_refused_by_its_name() {
        let policy = json!({"tools": {"ask": {"host": ["rm"]}, "need": "preferred"}});
        for (listed, to) in [("mcp__host__rm", To::Host), ("mcp__host__mv", To::Refuse)] {
            let native = Native { listed: Some(vec![listed.to_owned()]), ..Native::default() };
            let (mut engine, _) = engine(Wants { native, ..wants(policy.clone()) }, Vec::new());
            engine.hear(connected(ALL));
            engine.hear(Event::Opened("s".into(), Vec::new()));
            engine.release(&[]).unwrap();
            engine.say(By::Host, "Go", Vec::new()).unwrap();
            engine.hear(Event::Update("s".into(), Update::Tool(call_of("rm", of("host")))));
            engine.take_happened();
            let (ask, answered) = permission(1, "s");
            engine.hear(ask);
            assert!(matches!(&engine.take_happened()[0], Happening::Asked(request) if request.to == to), "{listed}");
            assert_eq!(answered.try_recv().is_ok_and(|answer| answer == "no".into()), to == To::Refuse, "{listed}");
        }
    }

    #[test]
    fn a_tool_to_approve_is_so_while_the_host_is_there_and_has_let_the_session_go_on() {
        let policy = json!({
            "approve": {"tools": {"host": ["rm"]}, "need": "preferred"},
            "requests": {"permissions": "refuse"},
            "model": {"value": "a", "locked": true},
            "on_disconnect": "refuse",
        });
        let working = || {
            let native = profile::native("claude", &wants(policy.clone()).policy, std::path::Path::new("/"));
            let (mut engine, _) = engine(Wants { native, ..wants(policy.clone()) }, Vec::new());
            let build =
                Build { name: "@agentclientprotocol/claude-agent-acp".to_owned(), version: "0.119.2".to_owned() };
            engine.hear(Event::Connected { sign_ins: Vec::new(), can: ALL, build, extensions: Vec::new() });
            engine.hear(Event::Opened("s".into(), settings("a", "low")));
            engine.release(&[]).unwrap();
            engine.say(By::Host, "Go", Vec::new()).unwrap();
            engine.hear(Event::Update("s".into(), Update::Tool(call_of("rm", of("host")))));
            engine
        };
        let ask = |engine: &mut Engine, id| {
            let (ask, answered) = permission(id, "s");
            engine.hear(ask);
            answered.try_recv()
        };
        let mut left = working();
        assert_eq!(ask(&mut left, 1), Ok("yes".into()));
        assert!(root(&left).starts_with("working"), "nobody is waited for");
        assert_eq!(left.host_left(), HostLeft::GoesOn);
        assert_eq!(ask(&mut left, 2), Ok("no".into()));

        let mut away = working();
        away.drive.as_mut().unwrap().wants.policy.on_disconnect = OnDisconnect::Wait(NonZeroU32::MIN);
        assert_eq!(away.host_left(), HostLeft::Waits(Duration::from_secs(1)));
        assert_eq!(ask(&mut away, 1), Ok("no".into()));
        away.release(&[]).unwrap();
        assert_eq!(ask(&mut away, 2), Ok("yes".into()), "it is back, and has let it go on");

        let mut held = working();
        held.hear(Event::Update("s".into(), Update::Settings(settings("b", "low"))));
        assert_eq!(ask(&mut held, 1), Ok("no".into()), "its model is not the one it is to have");
    }

    #[test]
    fn a_no_that_nobody_chose_is_never_for_good() {
        let refused = json!({"requests": {"permissions": "refuse"}});
        let unlisted = json!({"tools": {"ask": {"host": ["rm"]}, "need": "preferred"}});
        let left = json!({"on_disconnect": "refuse"});
        for policy in [refused, unlisted, left] {
            let native = Native { listed: policy["tools"].is_object().then(Vec::new), ..Native::default() };
            let (mut engine, _) = engine(Wants { native, ..wants(policy.clone()) }, Vec::new());
            engine.hear(connected(ALL));
            engine.hear(Event::Opened("s".into(), Vec::new()));
            engine.release(&[]).unwrap();
            engine.say(By::Host, "Go", Vec::new()).unwrap();
            engine.take_happened();
            let (ask, answered) = permission_or(("never", "Always reject", Effect::RejectAlways), 1, "s");
            engine.hear(ask);
            if policy["on_disconnect"].is_string() {
                assert_eq!(answered.try_recv(), Err(TryRecvError::Empty));
                assert_eq!(engine.host_left(), HostLeft::GoesOn);
            }
            assert_eq!(answered.try_recv(), Err(TryRecvError::Disconnected), "it is cancelled: {policy}");
            let happened = engine.take_happened();
            assert!(
                matches!(happened[..], [Happening::Asked(_), Happening::Closed { by: By::Policy, .. }]),
                "{policy}"
            );
            assert_eq!(root(&engine), "working");
        }
    }

    #[test]
    fn what_is_for_good_is_the_persons_alone_to_answer() {
        use Effect::{AllowAlways, AllowOnce, RejectAlways, RejectOnce, Unknown};
        let ask = json!({"ask": {"host": ["rm"]}, "need": "preferred"});
        let all = vec![AllowOnce, RejectOnce, AllowAlways, RejectAlways, Unknown];
        for (to, tools, offered) in [
            ("host", json!(null), vec![AllowOnce, RejectOnce]),
            ("terminal", json!(null), all.clone()),
            ("terminal", ask, vec![AllowOnce, RejectOnce, RejectAlways, Unknown]),
        ] {
            let (mut engine, _) = released(json!({"tools": tools, "requests": {"permissions": to}}));
            engine.say(By::Host, "Go", Vec::new()).unwrap();
            let (Event::Ask(Ask { id, what: Asked::Permission { session, call, change, answer, .. } }), _) =
                permission(1, "s")
            else {
                panic!("it is a request for permission")
            };
            let options = all.iter().map(|effect| Permission { id: "x".into(), name: String::new(), effect: *effect });
            let what = Asked::Permission { session, call, change, options: options.collect(), answer };
            engine.hear(Event::Ask(Ask { id, what }));
            let Some(Happening::Asked(Request { what: Requested::Permission { call, options }, .. })) =
                engine.take_happened().pop()
            else {
                panic!("it is asked for")
            };
            assert_eq!(options.iter().map(|option| option.effect).collect::<Vec<_>>(), offered, "{to}");
            assert_eq!(call.map(|call| call.title), Some("rm a".to_owned()));
        }
    }

    #[test]
    fn a_session_is_signed_in_for_by_the_program_or_not_begun() {
        let (mut engine, told) = engine(wants(json!({})), Vec::new());
        engine.hear(connected(ALL));
        told.take();
        engine.hear(Event::SignInNeeded("Who?".to_owned()));
        assert_eq!(
            engine.answer_for_host(None, HostAnswer::Way("x".into())),
            Err(Unanswered::Invalid("x: there is no such way to sign in".to_owned()))
        );
        assert_eq!(engine.answer_for_host(None, HostAnswer::Way("browser".into())), Ok(()));
        assert!(matches!(engine.answer_for_host(None, HostAnswer::Way("browser".into())), Err(Unanswered::Invalid(_))));
        assert_eq!(told.take(), [Command::SignIn("browser".into())]);
        engine.hear(Event::SignedIn);
        assert_eq!(told.take(), [Command::Open(None, Terms::default())]);

        for to in ["refuse", "host"] {
            let (mut engine, _) = self::engine(wants(json!({"requests": {"sign_in": to}})), Vec::new());
            engine.hear(connected(ALL));
            engine.hear(Event::SignInNeeded("Who?".to_owned()));
            if to == "host" {
                engine.answer_for_host(None, HostAnswer::Nothing).unwrap();
            }
            assert_eq!(not_begun(&mut engine), "Who?");
        }
    }

    #[test]
    fn an_agent_may_ask_only_for_what_someone_is_there_to_do() {
        let askable = |otherwise: To, requests: serde_json::Value| {
            let Askable { forms, sign_in_commands } =
                Drive::new(Wants { otherwise, ..wants(json!({"requests": requests})) }).askable();
            (forms, sign_in_commands)
        };
        assert_eq!(askable(To::Terminal, json!({})), (true, true));
        assert_eq!(askable(To::Host, json!({})), (true, false));
        assert_eq!(askable(To::Terminal, json!({"forms": "refuse", "sign_in": "host"})), (false, false));
        assert_eq!(askable(To::Terminal, json!({"forms": "host", "sign_in": "refuse"})), (true, false));
    }

    #[test]
    fn a_command_that_is_left_out_is_not_there_and_not_taken() {
        use crate::agent::AgentCommand;
        let (mut engine, told) = released(json!({"commands": {"allow": ["compact"]}}));
        let command = |name: &str| AgentCommand { name: name.to_owned(), about: String::new(), takes: None };
        engine.hear(Event::Update("s".into(), Update::Commands(vec![command("compact"), command("init")])));
        assert_eq!(engine.commands(), [command("compact")]);
        assert_eq!(engine.say(By::Person, "/init now", Vec::new()).unwrap_err().reason, Reason::Command);
        assert_eq!(told.take(), []);
        for fine in ["/usr/bin is a folder", "/ is the root", "/compact"] {
            assert!(engine.say(By::Host, fine, Vec::new()).is_ok(), "{fine}");
            engine.hear(Event::TurnEnded(Ending::Finished));
        }
    }

    #[test]
    fn servers_of_the_program_are_only_given_and_the_persons_are_no_concern_of_it() {
        let server = |name: &str, is_far: bool| McpServer {
            name: name.to_owned(),
            at: match is_far {
                true => ServerAt::Address { url: "http://127.0.0.1:1".to_owned(), headers: [].into() },
                false => ServerAt::Program { program: "/bin/sh".into(), args: Vec::new(), env: [].into() },
            },
        };
        let near = Can { reach: false, ..ALL };
        let native = Native { far: "it forgets", ..Native::default() };
        let given = |servers: &[&str]| Wants {
            servers: servers.iter().map(|&name| name.to_owned()).collect(),
            native: native.clone(),
            ..wants(json!({}))
        };
        let (mut unmet, told) = engine(given(&["host"]), vec![server("host", true)]);
        unmet.hear(connected(near));
        assert_eq!(not_begun(&mut unmet), "servers: fake cannot use host: it takes no server by address");
        assert_eq!(told.take(), []);

        let (mut met, told) = engine(given(&["host"]), vec![server("host", false), server("own", true)]);
        met.hear(connected(near));
        let terms = Terms { servers: vec![server("host", false)], ..Terms::default() };
        assert_eq!((told.take(), met.notice()), (vec![Command::Open(None, terms)], Some("fake cannot use own.")));
        met.hear(Event::Opened("s".into(), Vec::new()));
        let open = met.release(&[]).unwrap_err();
        assert_eq!(open.iter().map(|it| (it.part, it.source)).collect::<Vec<_>>(), [(Part::Servers, Source::Given)]);
        assert_eq!(open[0].why, "check that each server was asked for its tools", "its limit is of those by address");
        assert_eq!(met.say(By::Host, "Go", Vec::new()).unwrap_err().reason, Reason::Held);
        assert_eq!(met.release(&[Part::Servers]), Ok(()));

        let (mut far, _) = engine(given(&["host"]), vec![server("host", true)]);
        far.hear(connected(ALL));
        assert!(far.drive().unwrap().applied()[0].why.ends_with("; it forgets"));
    }

    #[test]
    fn a_session_made_under_another_policy_does_not_pass_for_one_made_under_this() {
        let policy = json!({"system_prompt": {"mode": "append", "text": "a"}});
        let print = Drive::new(wants(policy.clone())).fingerprint().to_owned();
        for (fingerprint, need, expected) in [
            (Some(print.clone()), Need::Required, Some(Source::Given)),
            (Some("other".to_owned()), Need::Required, None),
            (None, Need::Required, None),
            (None, Need::Preferred, Some(Source::None)),
        ] {
            let made_with = Some(MadeWith { fingerprint, need });
            let (mut engine, _) = engine(Wants { made_with, ..wants(policy.clone()) }, Vec::new());
            engine.hear(connected(ALL));
            match expected {
                Some(source) => assert!(sources(&engine).contains(&(Part::Session, source))),
                None => assert!(not_begun(&mut engine).starts_with("session: ")),
            }
        }
        // Where nothing shapes the session it is as any other, unless what it was made under did.
        let plain = Drive::new(wants(json!({}))).fingerprint().to_owned();
        for (fingerprint, expected) in [(None, true), (Some(plain), true), (Some(print), false)] {
            let made_with = Some(MadeWith { fingerprint, need: Need::Required });
            let (mut engine, _) = engine(Wants { made_with, ..wants(json!({})) }, Vec::new());
            engine.hear(connected(ALL));
            match expected {
                true => assert_eq!(sources(&engine), []),
                false => assert!(not_begun(&mut engine).starts_with("session: ")),
            }
        }
    }

    #[test]
    fn a_session_goes_on_with_the_prompt_it_was_made_with() {
        let policy = json!({"system_prompt": {"mode": "append", "text": "a", "need": "preferred"}});
        let print = Drive::new(wants(policy.clone())).fingerprint().to_owned();
        for (fingerprint, source) in [(print, Source::Agent), ("other".to_owned(), Source::None)] {
            let made_with = Some(MadeWith { fingerprint: Some(fingerprint), need: Need::Preferred });
            let (mut engine, _) = engine(Wants { made_with, ..wants(policy.clone()) }, Vec::new());
            engine.hear(connected(ALL));
            assert!(sources(&engine).contains(&(Part::SystemPrompt, source)));
        }
    }

    #[test]
    fn a_native_prompt_that_stays_with_the_session_is_none_when_resumed_under_another_policy() {
        let policy = json!({"system_prompt": {"mode": "append", "text": "a", "need": "preferred"}});
        let print = Drive::new(wants(policy.clone())).fingerprint().to_owned();
        let kept = Native {
            parts: vec![(Part::SystemPrompt, "")],
            tested: ("Fake", &["1"]),
            keeps_prompt: true,
            ..Native::default()
        };
        let no_acp = Can { be_told: false, be_told_anew: false, ..ALL };
        for (fingerprint, expected) in
            [(Some(print.clone()), Source::Profile), (Some("other".to_owned()), Source::None), (None, Source::None)]
        {
            let made_with = Some(MadeWith { fingerprint, need: Need::Preferred });
            let (mut engine, _) =
                engine(Wants { native: kept.clone(), made_with, ..wants(policy.clone()) }, Vec::new());
            engine.hear(connected(no_acp));
            assert!(sources(&engine).contains(&(Part::SystemPrompt, expected)));
        }
        // A failed local check keeps its own reason rather than being overwritten by the resume note.
        let failed = Checked {
            agent: "fake".to_owned(),
            name: "Fake".to_owned(),
            version: "1".to_owned(),
            way: String::new(),
            met: Vec::new(),
            failed: [(Part::SystemPrompt.name().to_owned(), "append: missing".to_owned())].into(),
        };
        let made_with = Some(MadeWith { fingerprint: Some("other".to_owned()), need: Need::Preferred });
        let (mut engine, _) =
            engine(Wants { native: kept, checked: vec![failed], made_with, ..wants(policy) }, Vec::new());
        engine.hear(connected(no_acp));
        let prompt = engine.drive().unwrap().applied().iter().find(|it| it.part == Part::SystemPrompt).unwrap();
        assert_eq!(prompt.source, Source::None);
        assert!(prompt.why.contains("append: missing"), "{}", prompt.why);
    }

    #[test]
    fn a_session_goes_on_in_the_way_in_which_it_was_told_of_the_prompt() {
        let policy = json!({"system_prompt": {"mode": "override", "text": "a"}});
        let native = Native { parts: vec![(Part::SystemPrompt, "")], tested: ("Fake", &["1"]), ..Native::default() };
        let come_to = |fingerprint: Option<String>| {
            let made_with = fingerprint.map(|it| MadeWith { fingerprint: Some(it), need: Need::Preferred });
            let by_protocol = Some(ByProtocol { native: Native::default(), agent: None });
            let (mut engine, _) =
                engine(Wants { native: native.clone(), by_protocol, made_with, ..wants(policy.clone()) }, Vec::new());
            engine.hear(connected(ALL));
            let drive = engine.drive().unwrap();
            let sources: Vec<_> = drive.applied().iter().map(|it| (it.part, it.source)).collect();
            (sources, drive.fingerprint().to_owned())
        };
        let own = Drive::new(wants(policy.clone())).fingerprint().to_owned();
        let (new, by_protocol) = come_to(None);
        assert_eq!((new, by_protocol == own), (vec![(Part::SystemPrompt, Source::Agent)], false));
        let alike = |source| vec![(Part::Session, Source::Given), (Part::SystemPrompt, source)];
        assert_eq!(come_to(Some(by_protocol.clone())), (alike(Source::Agent), by_protocol));
        assert_eq!(
            come_to(Some(own.clone())),
            (alike(Source::Profile), own),
            "it would not take it by the protocol now"
        );
    }

    #[test]
    fn what_an_agent_is_told_in_its_own_way_is_known_to_work_only_as_it_was_tried() {
        let native = |versions, own| Native {
            parts: vec![(Part::Tools, "")],
            tested: ("Fake", versions),
            own,
            ..Native::default()
        };
        let policy = json!({"tools": {}});
        let (mut met, _) = engine(Wants { native: native(&["0", "1"], None), ..wants(policy.clone()) }, Vec::new());
        met.hear(connected(ALL));
        met.hear(Event::Opened("s".into(), settings("a", "low")));
        assert_eq!(met.release(&[]), Ok(()));

        let (mut untried, told) =
            engine(Wants { native: native(&["2", "3"], None), ..wants(policy.clone()) }, Vec::new());
        untried.hear(connected(ALL));
        assert_eq!(not_begun(&mut untried), "tools: known to work in Fake 2 and 3, and this is Fake 1");
        assert_eq!(told.take(), [], "no session was opened");

        let another = Native { tested: ("Another", &["1"]), ..native(&[], None) };
        let (mut mistaken, _) = engine(Wants { native: another, ..wants(policy.clone()) }, Vec::new());
        mistaken.hear(connected(ALL));
        assert_eq!(not_begun(&mut mistaken), "tools: known to work in Another 1, and this is Fake 1");

        let (mut unread, told) = engine(Wants { native: native(&["1"], Some("host")), ..wants(policy) }, Vec::new());
        unread.hear(connected(ALL));
        unread.hear(Event::Opened("s".into(), settings("a", "low")));
        assert_eq!(not_begun(&mut unread), "tools: the agent did not take in what it was started with");
        assert_eq!(told.take().len(), 1, "nothing was set or asked");

        // That it says whose a tool is does not go by what it was started with.
        let says = Native { parts: vec![(Part::Approve, "")], ..native(&["1"], Some("host")) };
        let policy = json!({"approve": {"tools": {"docs": ["read"]}}});
        let (mut saying, _) = engine(Wants { native: says, ..wants(policy) }, Vec::new());
        saying.hear(connected(ALL));
        saying.hear(Event::Opened("s".into(), settings("a", "low")));
        assert_eq!(sources(&saying), [(Part::Approve, Source::Profile)]);

        let (mut kept, _) =
            engine(Wants { native: native(&["1"], Some("ask")), ..wants(json!({"tools": {}})) }, Vec::new());
        kept.hear(connected(ALL));
        kept.hear(Event::Opened("s".into(), settings("a", "low")));
        let to = Value::Named("code".to_owned());
        assert_eq!(kept.set(By::Person, "m".into(), to).unwrap_err().reason, Reason::Locked);

        let native = Native { amiss: vec![(Part::Tools, "leave it out")], ..Native::default() };
        let (mut hindered, _) = engine(Wants { native, ..wants(json!({"tools": {}})) }, Vec::new());
        hindered.hear(connected(ALL));
        assert_eq!(not_begun(&mut hindered), "tools: leave it out");

        let (mut plain, _) = engine(wants(json!({"tools": {}, "inherit": {"settings": true}})), Vec::new());
        plain.hear(connected(ALL));
        let why = not_begun(&mut plain);
        assert!(
            why.contains("tools: fake cannot be kept to a list of tools") && why.contains("inherit.project: "),
            "{why}"
        );
    }

    #[test]
    fn what_a_list_of_tools_turns_off_is_known_by_what_came_of_the_list() {
        let off = Part::Off(Function::WebSearch);
        let policy = json!({"tools": {"need": "preferred"}, "turn_off": {"web_search": "preferred"}});
        let come_to = |met: &[Part], failed: &[Part], version| {
            let checked = Checked {
                agent: "fake".to_owned(),
                name: "Fake".to_owned(),
                version: "1".to_owned(),
                way: String::new(),
                met: met.iter().map(|part| part.name().to_owned()).collect(),
                failed: failed.iter().map(|part| (part.name().to_owned(), "seen".to_owned())).collect(),
            };
            let parts = vec![(Part::Tools, ""), (off, "")];
            let native = Native { parts, tested: ("Fake", version), ..Native::default() };
            let wants = Wants { native, checked: vec![checked], ..wants(policy.clone()) };
            let (mut engine, _) = engine(wants, Vec::new());
            engine.hear(connected(ALL));
            sources(&engine)
        };
        let both = |source| [(Part::Tools, source), (off, source)];
        assert_eq!(come_to(&[Part::Tools], &[off], &["2"]), both(Source::Profile));
        assert_eq!(come_to(&[off], &[Part::Tools], &["1"]), both(Source::None));
        assert_eq!(come_to(&[off], &[], &["2"]), both(Source::Given));
        assert_eq!(come_to(&[off], &[], &["0"]), both(Source::Expected));
    }

    #[test]
    fn what_is_to_be_turned_off_is_off_for_sure_or_said_not_to_be() {
        let native = Native {
            parts: vec![
                (Part::Off(Function::WebSearch), ""),
                (Part::Off(Function::Subagents), "one of its own has it"),
            ],
            unsure: vec![Part::Off(Function::Subagents)],
            amiss: vec![(Part::Off(Function::WebFetch), "only with the search")],
            tested: ("Fake", &["1"]),
            ..Native::default()
        };
        let begun = |need: &str| {
            let turn_off =
                ["web_search", "web_fetch", "browser", "subagents"].map(|name| (name.to_owned(), json!(need)));
            let policy = json!({"turn_off": Json::from_iter(turn_off)});
            let (mut engine, _) = engine(Wants { native: native.clone(), ..wants(policy) }, Vec::new());
            engine.hear(connected(ALL));
            engine.hear(Event::Opened("s".into(), settings("a", "low")));
            engine
        };
        let expected = "turn_off.web_fetch: only with the search; \
                        turn_off.browser: fake cannot be made to go without it by any way that is known here";
        assert_eq!(not_begun(&mut begun("required")), expected);
        let preferred = begun("preferred");
        let found: Vec<_> = preferred.drive().unwrap().applied().iter().map(|it| it.source).collect();
        assert_eq!(found, [Source::Profile, Source::None, Source::None, Source::Given]);

        // An unsure part passes start as given, and waits for accept at release when required.
        for version in ["1", "2"] {
            let policy = json!({"turn_off": {"subagents": "required"}});
            let (mut engine, _) = engine(Wants { native: native.clone(), ..wants(policy) }, Vec::new());
            let build = Build { name: "Fake".to_owned(), version: version.to_owned() };
            engine.hear(Event::Connected { sign_ins: Vec::new(), can: ALL, build, extensions: Vec::new() });
            engine.hear(Event::Opened("s".into(), settings("a", "low")));
            assert_eq!(engine.take_happened(), [Happening::Begun], "{version}");
            assert_eq!(sources(&engine), [(Part::Off(Function::Subagents), Source::Given)], "{version}");
            assert_eq!(engine.release(&[]).unwrap_err()[0].part, Part::Off(Function::Subagents), "{version}");
            assert_eq!(engine.release(&[Part::Off(Function::Subagents)]), Ok(()), "{version}");
        }
    }

    #[test]
    fn versions_and_meta_extensions_decide_the_source_without_sending_a_prompt_twice() {
        let mut native = Native {
            parts: vec![(Part::SystemPrompt, "aside goes without it")],
            extensions: vec![(Part::SystemPrompt, profile::ANTIGRAVITY_SYSTEM_PROMPT_APPEND)],
            tested: ("Antigravity ACP Server", &["1.6.3"]),
            ..Native::default()
        };
        native.meta.insert("antigravity".to_owned(), json!({"systemPrompt": {"append": "Be brief"}}));
        let policy = json!({"system_prompt": {"mode": "append", "text": "Be brief", "need": "preferred"}});
        let run = |name: &str,
                   version: &str,
                   can: Can,
                   extensions: Vec<&'static str>,
                   made_with: Option<MadeWith>,
                   checked: Vec<Checked>| {
            let by_protocol = Some(ByProtocol { native: Native::default(), agent: None });
            let wants = Wants { native: native.clone(), by_protocol, checked, made_with, ..wants(policy.clone()) };
            let (mut engine, told) = self::engine(wants, Vec::new());
            let build = Build { name: name.to_owned(), version: version.to_owned() };
            engine.hear(Event::Connected { sign_ins: Vec::new(), can, build, extensions });
            (engine, told)
        };
        let none = Can { be_told: false, be_told_anew: false, ..ALL };
        let ext = vec![profile::ANTIGRAVITY_SYSTEM_PROMPT_APPEND];
        let agy = "Antigravity ACP Server";

        // Newer version without announcements: expected, keeps the option's observation and both versions.
        let (engine, told) = run(agy, "1.6.4", none, Vec::new(), None, Vec::new());
        let applied = &engine.drive().unwrap().applied()[0];
        assert_eq!(applied.source, Source::Expected);
        assert_eq!(
            applied.why,
            "known to work in Antigravity ACP Server 1.6.3, and this is Antigravity ACP Server 1.6.4; aside goes without it"
        );
        assert_eq!(told.take(), [Command::Open(None, Terms { meta: native.meta.clone(), ..Terms::default() })]);

        // Later by its numbers, or without any: expected. Older, or another program: only given, as it is told even so.
        for (name, version, source) in [
            (agy, "nightly", Source::Expected),
            (agy, "2026-12-25", Source::Expected),
            (agy, "", Source::Expected),
            (agy, "1.10.0", Source::Expected),
            (agy, "1.6.3-rc.1", Source::Expected),
            (agy, "1.6.2", Source::Given),
            (agy, "v1.6.2-rc.1", Source::Given),
            ("Other", "1.6.4", Source::Given),
        ] {
            let (engine, _) = run(name, version, none, Vec::new(), None, Vec::new());
            assert_eq!(sources(&engine), [(Part::SystemPrompt, source)], "{name} {version}");
        }

        // _meta announcement alone: agent on any version, prompt goes only in _meta, and NotOpened does not retry.
        for version in ["1.6.0", "1.6.4", "nightly"] {
            let (mut engine, told) = run(agy, version, none, ext.clone(), None, Vec::new());
            assert_eq!(sources(&engine), [(Part::SystemPrompt, Source::Agent)], "{version}");
            let sent = told.take();
            assert_eq!(sent, [Command::Open(None, Terms { meta: native.meta.clone(), ..Terms::default() })]);
            engine.hear(Event::NotOpened("no".to_owned()));
            assert_eq!(told.take(), [], "no retry with _meta still attached");
            assert_eq!(not_begun(&mut engine), "no");
        }

        // Local check failure overrides _meta announcement.
        let failed = vec![Checked {
            agent: "fake".to_owned(),
            name: agy.to_owned(),
            version: "1.6.4".to_owned(),
            way: String::new(),
            met: Vec::new(),
            failed: [("system_prompt".to_owned(), "missing".to_owned())].into(),
        }];
        let (engine, _) = run(agy, "1.6.4", none, ext.clone(), None, failed);
        assert_eq!(sources(&engine), [(Part::SystemPrompt, Source::None)]);

        // Both ACP and _meta on a new session: ACP wins, _meta is cleared, and refusal retries without either.
        let (mut engine, told) = run(agy, "1.6.4", ALL, ext.clone(), None, Vec::new());
        assert_eq!(sources(&engine), [(Part::SystemPrompt, Source::Agent)]);
        let expected_prompt = wants(policy.clone()).policy.system_prompt;
        assert_eq!(told.take(), [Command::Open(None, Terms { system_prompt: expected_prompt, ..Terms::default() })]);
        engine.hear(Event::NotOpened("no prompt".to_owned()));
        assert_eq!(told.take(), [Command::Open(None, Terms::default())], "neither ACP nor _meta");
        assert_eq!(sources(&engine), [(Part::SystemPrompt, Source::None)]);

        // Both ACP and _meta on a resumed native session: keeps _meta only, and refusal does not retry.
        let own = Drive::new(wants(policy.clone())).fingerprint().to_owned();
        let made = Some(MadeWith { fingerprint: Some(own), need: Need::Required });
        let (mut engine, told) = run(agy, "1.6.4", ALL, ext, made, Vec::new());
        assert_eq!(sources(&engine), [(Part::Session, Source::Given), (Part::SystemPrompt, Source::Agent)]);
        assert_eq!(told.take(), [Command::Open(None, Terms { meta: native.meta.clone(), ..Terms::default() })]);
        engine.hear(Event::NotOpened("no".to_owned()));
        assert_eq!(told.take(), [], "must not retry and report none while _meta carries the prompt");
    }

    #[test]
    fn a_newer_version_also_approves_chosen_tools_and_never_unknown_ones() {
        let policy = json!({
            "approve": {"tools": {"docs": ["read"]}},
            "requests": {"permissions": "refuse"},
        });
        let native = profile::native("claude", &wants(policy.clone()).policy, std::path::Path::new("/"));
        let (mut engine, _) = engine(Wants { native, ..wants(policy) }, Vec::new());
        let build = Build { name: "@agentclientprotocol/claude-agent-acp".to_owned(), version: "0.120.0".to_owned() };
        engine.hear(Event::Connected { sign_ins: Vec::new(), can: ALL, build, extensions: Vec::new() });
        engine.hear(Event::Opened("s".into(), settings("a", "low")));
        assert_eq!(sources(&engine), [(Part::Approve, Source::Expected)]);
        assert_eq!(engine.release(&[]), Ok(()));
        engine.say(By::Host, "Go", Vec::new()).unwrap();

        let ask = |engine: &mut Engine, id, call| {
            engine.hear(Event::Update("s".into(), Update::Tool(call)));
            let (ask, answered) = permission(id, "s");
            engine.hear(ask);
            answered.try_recv()
        };
        assert_eq!(ask(&mut engine, 1, call_of("read", of("docs"))), Ok("yes".into()));
        assert_eq!(ask(&mut engine, 2, call_of("brand_new_tool", Origin::Own)), Ok("no".into()));
        assert_eq!(ask(&mut engine, 3, call_of("brand_new_tool", Origin::Unsaid)), Ok("no".into()));
        assert_eq!(ask(&mut engine, 4, call_of("brand_new_tool", of("docs"))), Ok("no".into()));
    }

    #[test]
    fn what_waited_too_long_is_refused_once_and_says_what_it_came_to() {
        let asked = |engine: &mut Engine, id, kind: &str| -> Box<dyn Fn() -> String> {
            let once = ("no", "Reject", Effect::RejectOnce);
            let for_good = ("never", "Always reject", Effect::RejectAlways);
            if kind == "form" {
                let (sender, answered) = mpsc::channel();
                let answer = Answer::new(move |content: Option<Content>| drop(sender.send(content)));
                let (message, form) = ("Which?".to_owned(), Some(Form::new(Vec::new())));
                let what = Asked::Question { session: Some("s".into()), message, form, answer };
                engine.hear(Event::Ask(Ask { id, what }));
                return Box::new(move || format!("{:?}", answered.try_recv()));
            }
            let (ask, answered) = permission_or(if kind == "once" { once } else { for_good }, id, "s");
            engine.hear(ask);
            Box::new(move || format!("{:?}", answered.try_recv().map(|it| it.to_string())))
        };
        let closed = |engine: &mut Engine| -> Vec<(By, Outcome)> {
            let of = |it| if let Happening::Closed { by, outcome, .. } = it { Some((by, outcome)) } else { None };
            engine.take_happened().into_iter().filter_map(of).collect()
        };
        let (mut engine, _) = released(json!({"requests": {"timeout": 30}}));
        assert_eq!(engine.drive().unwrap().patience(), Some(Duration::from_secs(30)));
        engine.say(By::Host, "Go", Vec::new()).unwrap();
        for (id, kind, outcome, answered) in [
            (1, "once", Outcome::Refused, r#"Ok("no")"#),
            (2, "for good", Outcome::Cancelled, "Err(Disconnected)"),
            (3, "form", Outcome::Declined, "Ok(None)"),
        ] {
            let answer = asked(&mut engine, id, kind);
            assert_eq!(engine.requests_for_host().len(), 1);
            engine.time_out(Some(id));
            engine.time_out(Some(id));
            assert_eq!(answer(), answered, "{kind}");
            assert_eq!(engine.answer_for_host(Some(id), HostAnswer::Nothing), Err(Unanswered::Closed), "{kind}");
            assert_eq!(closed(&mut engine), [(By::Timeout, outcome)], "{kind}: once");
        }
        // An answer that is there first is the one that counts.
        let answer = asked(&mut engine, 4, "once");
        engine.answer_for_host(Some(4), HostAnswer::Option("yes".into())).unwrap();
        engine.time_out(Some(4));
        assert_eq!((answer(), closed(&mut engine)), (r#"Ok("yes")"#.to_owned(), vec![(By::Host, Outcome::Allowed)]));

        // One that is the person's has all the time there is.
        let (mut engine, _) = released(json!({"requests": {"permissions": "terminal", "timeout": 30}}));
        engine.say(By::Host, "Go", Vec::new()).unwrap();
        let answer = asked(&mut engine, 1, "once");
        assert_eq!(engine.requests_for_host(), []);
        engine.time_out(Some(1));
        assert_eq!((answer(), closed(&mut engine)), ("Err(Empty)".to_owned(), vec![]));
        engine.hear(Event::Withdrawn(1));
        assert_eq!(closed(&mut engine), [(By::Agent, Outcome::Cancelled)]);
    }

    #[test]
    fn signing_in_comes_to_an_end_that_is_told() {
        let begin = || {
            let (mut engine, _) = engine(wants(json!({"requests": {"timeout": 30}})), Vec::new());
            engine.hear(connected(ALL));
            engine.hear(Event::SignInNeeded("Expired".to_owned()));
            engine
        };
        let of = |outcome, by| Happening::Closed { id: None, by, outcome };
        let mut late = begin();
        late.time_out(None);
        let happened = late.take_happened();
        assert_eq!(happened[1], of(Outcome::Declined, By::Timeout));
        assert!(matches!(&happened[2], Happening::NotBegun(why, _) if why == "Expired"), "{happened:?}");

        // A way that came to nothing is another request, and what works is the end of it.
        let mut tried = begin();
        tried.answer_for_host(None, HostAnswer::Way("browser".into())).unwrap();
        tried.hear(Event::SignInNeeded("Not you".to_owned()));
        tried.answer_for_host(None, HostAnswer::Way("browser".into())).unwrap();
        tried.hear(Event::SignedIn);
        let happened = tried.take_happened();
        assert!(
            matches!(&happened[..], [Happening::Asked(_), failed, Happening::Asked(_), worked]
                if *failed == of(Outcome::Failed, By::Agent) && *worked == of(Outcome::SignedIn, By::Agent)),
            "{happened:?}"
        );
    }

    #[test]
    fn a_session_waits_for_the_program_to_come_back_and_to_let_it_go_on() {
        let policy = json!({"on_disconnect": {"wait": 60}});
        let (mut engine, _) = self::engine(wants(policy.clone()), Vec::new());
        engine.hear(connected(ALL));
        assert_eq!(engine.host_left(), HostLeft::Ends, "there is nothing yet to come back to");

        let (mut engine, told) = released(policy);
        let turn = engine.say(By::Host, "Go", Vec::new()).unwrap();
        told.take();
        assert_eq!(engine.host_left(), HostLeft::Waits(Duration::from_secs(60)));
        let (ask, answered) = permission(1, "s");
        engine.hear(ask);
        assert_eq!((answered.try_recv(), told.take()), (Err(TryRecvError::Empty), vec![]), "the work goes on");
        assert_eq!((engine.turn(), engine.requests_for_host().len()), (Some(turn), 1));
        engine.answer_for_host(Some(1), HostAnswer::Option("yes".into())).unwrap();
        engine.hear(Event::TurnEnded(Ending::Finished));
        for by in [By::Host, By::Person] {
            assert_eq!(engine.say(by, "More", Vec::new()).unwrap_err().reason, Reason::Held);
        }
        assert_eq!((engine.release(&[]), engine.say(By::Host, "More", Vec::new()).is_ok()), (Ok(()), true));
    }

    #[test]
    fn once_the_program_is_gone_the_session_ends_or_goes_on_without_it() {
        let (mut engine, _) = released(json!({}));
        assert_eq!(engine.host_left(), HostLeft::Ends);

        let (mut engine, _) = self::engine(wants(json!({"on_disconnect": "refuse"})), Vec::new());
        engine.hear(connected(ALL));
        engine.hear(Event::Opened("s".into(), Vec::new()));
        assert_eq!(engine.host_left(), HostLeft::Ends, "nothing was let begin");

        let (mut engine, _) = released(json!({"on_disconnect": "refuse"}));
        engine.say(By::Host, "Go", Vec::new()).unwrap();
        let [first, second] = [1, 2].map(|id| permission(id, "s"));
        engine.hear(first.0);
        assert_eq!(engine.host_left(), HostLeft::GoesOn);
        assert_eq!(first.1.try_recv(), Ok("no".into()));
        engine.hear(second.0);
        assert_eq!((second.1.try_recv(), root(&engine)), (Ok("no".into()), "working".to_owned()));
        engine.hear(Event::TurnEnded(Ending::Finished));
        assert_eq!(why(engine.say(By::Person, "Go on", Vec::new())), "");
    }
}
