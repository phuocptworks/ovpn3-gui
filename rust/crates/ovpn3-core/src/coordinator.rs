use crate::model::*;
use std::collections::{HashMap, HashSet};
/// StartRound là một vé duy nhất: adapter gọi Ready rồi Connect, không phát lại khi mơ hồ.
pub struct Coordinator {
    telemetry: crate::telemetry::Telemetry,
    epoch: Epoch,
    view: ViewState,
    attempts: HashMap<ProfileKey, Attempt>,
    stopping: HashSet<SessionRef>,
    next: u64,
    seq: u64,
    pub config_stale: bool,
    pub errors: Vec<Error>,
}
impl Coordinator {
    pub fn new(epoch: Epoch) -> Self {
        Self {
            telemetry: crate::telemetry::Telemetry::default(),
            epoch,
            view: ViewState::default(),
            attempts: HashMap::new(),
            stopping: HashSet::new(),
            next: 0,
            seq: 0,
            config_stale: false,
            errors: vec![],
        }
    }
    pub fn view(&self) -> &ViewState {
        &self.view
    }
    /// Các attempt còn đang tạo, chưa từng kết nối thành công.
    pub fn pending_attempts(&self) -> impl Iterator<Item = &Attempt> {
        self.attempts
            .values()
            .filter(|attempt| !attempt.ever_connected)
    }
    fn effect(
        &mut self,
        verb: Verb,
        profile: Option<ProfileKey>,
        session: Option<SessionRef>,
        round: Option<u64>,
    ) -> Effect {
        self.next += 1;
        Effect {
            fence: Fence {
                epoch: self.epoch.clone(),
                op_id: self.next,
            },
            verb,
            profile,
            session,
            round,
        }
    }
    pub fn rebind(&mut self, epoch: Epoch) {
        self.config_stale |= epoch.config_owner != self.epoch.config_owner;
        if epoch.bus != self.epoch.bus || epoch.session_owner != self.epoch.session_owner {
            self.telemetry = crate::telemetry::Telemetry::default();
            self.attempts.clear();
            self.view.app_created_sessions.clear();
            self.stopping.clear();
            self.view.coverage = Coverage::Failed;
        }
        self.epoch = epoch;
        self.seq = 0;
    }
    pub fn snapshot(
        &mut self,
        epoch: &Epoch,
        seq: u64,
        profiles: Vec<ConfigRef>,
        sessions: Vec<Session>,
        coverage: Coverage,
    ) {
        if epoch != &self.epoch || seq <= self.seq {
            return;
        }
        self.seq = seq;
        self.view.coverage = coverage;
        if coverage == Coverage::Failed {
            return;
        }
        self.config_stale = self.epoch.config_owner.is_none();
        self.view.profiles = profiles;
        self.view.sessions = sessions;
        for a in self.attempts.values_mut() {
            if self
                .view
                .sessions
                .iter()
                .any(|s| Some(&s.reference) == a.session.as_ref() && s.phase == Phase::Connected)
            {
                a.ever_connected = true;
            }
        }
    }
    pub fn connect(&mut self, key: &ProfileKey) -> Option<Effect> {
        if self.view.coverage != Coverage::Complete
            || self.attempts.contains_key(key)
            || !self
                .view
                .profiles
                .iter()
                .any(|p| &p.key == key && p.usable && p.access == Access::Current)
            || self
                .view
                .sessions
                .iter()
                .any(|s| s.profile.as_ref() == Some(key) && s.phase != Phase::Done)
        {
            return None;
        }
        let e = self.effect(Verb::NewTunnel, Some(key.clone()), None, None);
        self.attempts.insert(
            key.clone(),
            Attempt {
                id: e.fence.op_id,
                profile: key.clone(),
                fence: e.fence.clone(),
                session: None,
                cancel_requested: false,
                ever_connected: false,
                started_round: None,
                outcome: None,
            },
        );
        Some(e)
    }
    pub fn created(
        &mut self,
        fence: &Fence,
        outcome: Outcome,
        session: Option<SessionRef>,
    ) -> Vec<Effect> {
        if fence.epoch.bus != self.epoch.bus
            || fence.epoch.session_owner != self.epoch.session_owner
        {
            return vec![];
        }
        let Some(a) = self
            .attempts
            .values_mut()
            .find(|a| &a.fence == fence && a.outcome.is_none())
        else {
            return vec![];
        };
        a.outcome = Some(outcome);
        if outcome != Outcome::Ok {
            self.errors.push(Error {
                operation: Verb::NewTunnel,
                outcome,
            });
            if matches!(outcome, Outcome::Denied | Outcome::Failed) {
                let key = a.profile.clone();
                self.attempts.remove(&key);
            }
            return vec![];
        }
        let Some(s) = session else { return vec![] };
        a.session = Some(s.clone());
        self.view.sessions.retain(|x| x.reference.path != s.path);
        self.view.sessions.push(Session {
            reference: s.clone(),
            profile: Some(a.profile.clone()),
            phase: Phase::Connecting,
            access: Access::Current,
        });
        self.view.app_created_sessions.insert(s.clone());
        if a.cancel_requested {
            return self.disconnect(&s).into_iter().collect();
        }
        vec![]
    }
    pub fn start_round(&mut self, s: &SessionRef, round: u64) -> Vec<Effect> {
        let Some(a) = self
            .attempts
            .values_mut()
            .find(|a| a.session.as_ref() == Some(s))
        else {
            return vec![];
        };
        if a.cancel_requested
            || self.stopping.contains(s)
            || a.started_round.is_some_and(|r| round <= r)
        {
            return vec![];
        }
        a.started_round = Some(round);
        vec![self.effect(Verb::StartRound, None, Some(s.clone()), Some(round))]
    }
    pub fn cancel(&mut self, key: &ProfileKey) -> Option<Effect> {
        let a = self.attempts.get_mut(key)?;
        if a.ever_connected {
            return None;
        }
        if a.session.is_none() && a.outcome.is_some() {
            self.attempts.remove(key);
            return None;
        }
        a.cancel_requested = true;
        let s = a.session.clone();
        s.and_then(|s| self.disconnect(&s))
    }
    pub fn disconnect(&mut self, s: &SessionRef) -> Option<Effect> {
        if !self.view.app_created_sessions.contains(s)
            && !self
                .view
                .sessions
                .iter()
                .any(|x| &x.reference == s && x.access == Access::Current)
        {
            return None;
        }
        if !self.stopping.insert(s.clone()) {
            return None;
        }
        for x in &mut self.view.sessions {
            if &x.reference == s {
                x.phase = Phase::Disconnecting;
            }
        }
        Some(self.effect(Verb::Disconnect, None, Some(s.clone()), None))
    }
    /// Gỡ trạng thái đang ngắt khi D-Bus trả lỗi khác NotFound để người dùng bấm lại được.
    pub fn disconnect_failed(&mut self, s: &SessionRef, restore_phase: Phase) {
        self.stopping.remove(s);
        for x in &mut self.view.sessions {
            if &x.reference == s && x.phase == Phase::Disconnecting {
                x.phase = restore_phase;
            }
        }
    }
    pub fn cancel_failed(&mut self, key: &ProfileKey, s: &SessionRef, restore_phase: Phase) {
        if let Some(a) = self.attempts.get_mut(key) {
            a.cancel_requested = false;
        }
        self.disconnect_failed(s, restore_phase);
    }
    pub fn ended(&mut self, epoch: &Epoch, s: &SessionRef) {
        if epoch != &self.epoch {
            return;
        }
        self.telemetry.remove(s);
        self.view.sessions.retain(|x| &x.reference != s);
        self.attempts.retain(|_, a| a.session.as_ref() != Some(s));
        self.view.app_created_sessions.remove(s);
        self.stopping.remove(s);
    }
    /// Điểm vào số liệu của adapter: loại epoch cũ và incarnation không còn hiện hành.
    pub fn reconnect(&mut self, session: &SessionRef, now: f64) {
        self.telemetry.reconnect(session, now);
    }
    pub fn metrics(
        &mut self,
        epoch: &Epoch,
        session: &SessionRef,
        timestamp: f64,
        counters: Option<(u64, u64)>,
    ) -> bool {
        if epoch != &self.epoch
            || !self
                .view
                .sessions
                .iter()
                .any(|s| &s.reference == session && s.access == Access::Current)
        {
            return false;
        }
        self.telemetry.sample(session.clone(), timestamp, counters);
        true
    }
    pub fn telemetry(&self) -> &crate::telemetry::Telemetry {
        &self.telemetry
    }
    pub fn on_wake(&mut self, timestamp: f64) {
        self.telemetry.on_wake(timestamp);
        self.view.coverage = Coverage::Failed;
    }
    pub fn request_quit(&mut self) -> Vec<Effect> {
        let keys: Vec<_> = self
            .attempts
            .iter()
            .filter(|(_, a)| !a.ever_connected)
            .map(|(k, _)| k.clone())
            .collect();
        keys.iter().filter_map(|k| self.cancel(k)).collect()
    }
}
