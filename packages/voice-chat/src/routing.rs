use std::collections::{BTreeSet, HashMap, HashSet};

use shade_core::connection::ClientId;

use crate::VoiceRouting;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Targets {
    Nobody,
    AllExcept(ClientId),
    Some(Vec<ClientId>),
}

#[derive(Debug)]
pub struct Router {
    pub mode: VoiceRouting,
    members: BTreeSet<ClientId>,
    muted: HashSet<ClientId>,
    deafened: HashSet<ClientId>,
    groups: HashMap<ClientId, String>,
    listeners: HashMap<ClientId, HashSet<ClientId>>,
    allowed: HashSet<(ClientId, ClientId)>,
}

impl Default for Router {
    fn default() -> Self {
        Self::new(VoiceRouting::Everyone)
    }
}

impl Router {
    pub fn new(mode: VoiceRouting) -> Self {
        Self {
            mode,
            members: BTreeSet::new(),
            muted: HashSet::new(),
            deafened: HashSet::new(),
            groups: HashMap::new(),
            listeners: HashMap::new(),
            allowed: HashSet::new(),
        }
    }

    pub fn add(&mut self, client: ClientId) -> bool {
        self.members.insert(client)
    }

    pub fn remove(&mut self, client: ClientId) -> bool {
        let removed = self.members.remove(&client);
        self.muted.remove(&client);
        self.deafened.remove(&client);
        self.groups.remove(&client);
        self.listeners.remove(&client);
        for list in self.listeners.values_mut() {
            list.remove(&client);
        }
        self.allowed.retain(|(speaker, listener)| *speaker != client && *listener != client);
        removed
    }

    pub fn is_member(&self, client: ClientId) -> bool {
        self.members.contains(&client)
    }

    pub fn members(&self) -> Vec<ClientId> {
        self.members.iter().copied().collect()
    }

    pub fn set_muted(&mut self, client: ClientId, muted: bool) -> bool {
        if muted { self.muted.insert(client) } else { self.muted.remove(&client) }
    }

    pub fn is_muted(&self, client: ClientId) -> bool {
        self.muted.contains(&client)
    }

    pub fn set_deafened(&mut self, client: ClientId, deafened: bool) {
        if deafened {
            self.deafened.insert(client);
        } else {
            self.deafened.remove(&client);
        }
    }

    pub fn is_deafened(&self, client: ClientId) -> bool {
        self.deafened.contains(&client)
    }

    pub fn set_group(&mut self, client: ClientId, group: Option<String>) {
        match group.filter(|group| !group.is_empty()) {
            Some(group) => {
                self.groups.insert(client, group);
            }
            None => {
                self.groups.remove(&client);
            }
        }
    }

    pub fn group(&self, client: ClientId) -> Option<&str> {
        self.groups.get(&client).map(String::as_str)
    }

    pub fn set_listeners(&mut self, speaker: ClientId, listeners: Option<Vec<ClientId>>) {
        match listeners {
            Some(list) => {
                self.listeners.insert(speaker, list.into_iter().collect());
            }
            None => {
                self.listeners.remove(&speaker);
            }
        }
    }

    pub fn listeners_of(&self, speaker: ClientId) -> Option<Vec<ClientId>> {
        self.listeners.get(&speaker).map(|list| {
            let mut list: Vec<ClientId> = list.iter().copied().collect();
            list.sort_unstable();
            list
        })
    }

    pub fn set_filter_results(&mut self, allowed: HashSet<(ClientId, ClientId)>) {
        self.allowed = allowed;
    }

    pub fn pairs(&self) -> Vec<(ClientId, ClientId)> {
        let mut pairs = Vec::new();
        for &speaker in &self.members {
            for &listener in &self.members {
                if speaker != listener {
                    pairs.push((speaker, listener));
                }
            }
        }
        pairs
    }

    pub fn can_hear(&self, listener: ClientId, speaker: ClientId) -> bool {
        if !self.members.contains(&listener) || !self.members.contains(&speaker) {
            return false;
        }
        if self.muted.contains(&speaker) || self.deafened.contains(&listener) {
            return false;
        }
        if let Some(list) = self.listeners.get(&speaker) {
            return list.contains(&listener);
        }
        if listener == speaker {
            return false;
        }
        match self.mode {
            VoiceRouting::Everyone => true,
            VoiceRouting::Groups => self.groups.get(&speaker) == self.groups.get(&listener),
            VoiceRouting::Filter => self.allowed.contains(&(speaker, listener)),
            VoiceRouting::Manual => false,
        }
    }

    pub fn targets(&self, speaker: ClientId) -> Targets {
        if !self.members.contains(&speaker) || self.muted.contains(&speaker) {
            return Targets::Nobody;
        }
        let everyone_else = self.mode == VoiceRouting::Everyone && self.deafened.is_empty() && !self.listeners.contains_key(&speaker);
        if everyone_else {
            return if self.members.len() > 1 { Targets::AllExcept(speaker) } else { Targets::Nobody };
        }
        let list: Vec<ClientId> = self.members.iter().copied().filter(|&listener| self.can_hear(listener, speaker)).collect();
        if list.is_empty() { Targets::Nobody } else { Targets::Some(list) }
    }
}
