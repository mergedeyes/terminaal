//! The sidebar's SSH section: hosts saved in Terminaal (add, edit,
//! delete -- stored via `ssh::save_hosts`) and the hosts from
//! `~/.ssh/config` (read-only, but can be copied into the saved list).
//! Connecting opens a tab ([`SidebarAction::Connect`]) with a host's
//! default login or any of its others.
//!
//! A selected host's stored host key (`known_hosts`) folds out below its
//! buttons, where it can be removed after asking ([`HostKeys`]); so does
//! putting a key from the store on its server ([`InstallView`] →
//! [`SidebarAction::InstallKey`], see `ssh::install_key`).
//!
//! The host form shows what most hosts need -- address, logins, jump
//! host. Port forwards, synced folders and all other options fold out
//! below it; a form opens those fold-outs that have something set.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use egui::{Align, CollapsingHeader, ComboBox, CornerRadius, Frame, Layout, Margin, RichText, TextEdit, Ui};

use crate::commands::Family;
use crate::i18n::t;
use crate::sftp::sync::{SyncDirection, SyncPair};
use crate::ssh::options::{
    AddressFamily, Forward, ForwardAgent, ForwardKind, HOST_COLORS, HostKeyCheck, Options, Target, parse_host_color,
};
use crate::ssh::install_key::KeyToInstall;
use crate::ssh::{self, Catalog, Host, Login, Protocol, SshTarget, keys, known_hosts};
use crate::tn5250;
use crate::ssh::forward::ForwardState;
use crate::ui::sidebar::{SidebarAction, TabForwards};
use crate::ui::theme;
use crate::ui::widgets::{Status, list_row, section_title, weak};

/// Hosts and keys, shared by the SSH and key sections -- renaming a key
/// has to reach the hosts that use it.
pub struct SshData {
    pub catalog: Catalog,
    /// Set if hosts.toml or keys.toml couldn't be read. Saving is refused
    /// then, so a broken file never gets overwritten with an empty list.
    pub hosts_error: Option<String>,
    pub keys_error: Option<String>,
    /// Counts the times the saved hosts changed (saved, reloaded): others
    /// holding on to a host's settings know to look again.
    pub hosts_generation: u64,
}

impl SshData {
    pub fn load() -> Self {
        let (saved, hosts_error) = split(ssh::load_hosts());
        let (keys, keys_error) = split(keys::load_keys());
        Self { catalog: Catalog { saved, config: ssh::ssh_config_hosts(), keys }, hosts_error, keys_error, hosts_generation: 0 }
    }

    pub fn reload(&mut self) {
        let generation = self.hosts_generation + 1;
        *self = Self::load();
        self.hosts_generation = generation;
    }

    /// Apply `change` to a copy of the saved hosts and write that. Only
    /// once it's on disk does the change reach `self.catalog`, so a failed
    /// save never leaves the list showing something that isn't saved.
    pub fn update_hosts(&mut self, change: impl FnOnce(&mut Vec<Host>)) -> Result<(), String> {
        if self.hosts_error.is_some() {
            return Err(t!("ssh-store-unreadable", file = "hosts.toml"));
        }
        let mut hosts = self.catalog.saved.clone();
        change(&mut hosts);
        ssh::save_hosts(&hosts)?;
        self.catalog.saved = hosts;
        self.hosts_generation += 1;
        Ok(())
    }

    /// Same as [`SshData::update_hosts`], for the key store.
    pub fn update_keys(&mut self, change: impl FnOnce(&mut Vec<keys::Key>)) -> Result<(), String> {
        if self.keys_error.is_some() {
            return Err(t!("ssh-store-unreadable", file = "keys.toml"));
        }
        let mut keys = self.catalog.keys.clone();
        change(&mut keys);
        keys::save_keys(&keys)?;
        self.catalog.keys = keys;
        Ok(())
    }
}

fn split<T: Default>(result: Result<T, String>) -> (T, Option<String>) {
    match result {
        Ok(value) => (value, None),
        Err(err) => (T::default(), Some(err)),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Selection {
    Saved(usize),
    Config(usize),
}

pub struct SshPanel {
    selected: Option<Selection>,
    editor: Option<HostEditor>,
    /// Saved host whose delete button was clicked once.
    confirm_delete: Option<usize>,
    /// The selected host's known_hosts entries, while shown.
    host_keys: Option<HostKeys>,
    /// Putting a key on the selected host's server, while shown.
    install: Option<InstallView>,
    status: Option<Status>,
    /// Every theme's name, for a host's own theme.
    theme_names: Vec<String>,
}

/// Where a host's key is stored and what's stored for it.
struct HostKeys {
    selection: Selection,
    /// The host as known_hosts names it: `host` or `[host]:port`.
    entry: String,
    host: String,
    port: u16,
    file: Option<PathBuf>,
    /// Read when shown and after removing; an error message otherwise.
    entries: Result<Vec<known_hosts::Entry>, String>,
    /// Removing was clicked once.
    confirm: bool,
}

/// A login of a saved host, by its place and its user name -- the host
/// may change while a key is on its way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoginRef {
    /// The host's name.
    pub host: String,
    /// In [`Host::all_logins`].
    pub index: usize,
    pub user: String,
}

/// Putting a key on a server ([`SidebarAction::InstallKey`]).
pub struct InstallRequest {
    /// The host, logging in with that key alone: once it's there, that
    /// works without a password; until then the password comes next.
    pub target: SshTarget,
    pub key: KeyToInstall,
    /// The saved host's login that logs in with the key from then on.
    pub use_key: Option<LoginRef>,
}

/// Which key goes on the selected host's server, for which login.
struct InstallView {
    selection: Selection,
    /// In [`Host::all_logins`].
    login: usize,
    /// The key's name in the store.
    key: Option<String>,
    /// That login logs in with the key from then on (saved hosts).
    use_key: bool,
}

impl InstallView {
    fn new(data: &SshData, host: &Host, selection: Selection) -> Self {
        let mut view = Self { selection, login: 0, key: None, use_key: true };
        view.pick_key(data, host);
        view
    }

    /// The login's own key if it has one, else the one picked so far,
    /// else the first in the store.
    fn pick_key(&mut self, data: &SshData, host: &Host) {
        let known = |name: &String| data.catalog.keys.iter().any(|key| &key.name == name);
        let own = host.all_logins().get(self.login).and_then(|login| login.key.clone()).filter(known);
        let kept = self.key.take().filter(known);
        self.key = own.or(kept).or_else(|| data.catalog.keys.first().map(|key| key.name.clone()));
    }

    /// The tab's request: `host`, logged in as the chosen login with the
    /// chosen key.
    fn request(&self, data: &SshData, host: &Host) -> Result<InstallRequest, String> {
        let name = self.key.clone().unwrap_or_default();
        let key = data
            .catalog
            .keys
            .iter()
            .find(|key| key.name == name)
            .ok_or_else(|| t!("catalog-key-gone", key = &name, host = &host.name))?;
        let install = KeyToInstall::of(key)?;
        let login = host.all_logins().into_iter().nth(self.login).unwrap_or_default();
        let base = host.with_login(self.login).unwrap_or_else(|| host.clone());
        let target = data.catalog.target(&Host { key: Some(name.clone()), ..base })?;
        let saved = matches!(self.selection, Selection::Saved(_));
        let use_key = (saved && self.use_key && login.key.as_deref() != Some(name.as_str()))
            .then(|| LoginRef { host: host.name.clone(), index: self.login, user: login.user.clone() });
        Ok(InstallRequest { target, key: install, use_key })
    }

    /// `true` when Install was clicked.
    fn show(&mut self, ui: &mut Ui, data: &SshData, host: &Host) -> bool {
        let logins = host.all_logins();
        let (mut install, mut login_changed) = (false, false);
        ui.add_space(4.0);
        Frame::group(ui.style()).fill(theme::colors().row).inner_margin(Margin::same(8)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(t!("install-key-title")).strong());
            ui.label(weak(t!("install-key-explain")).size(11.0));
            ui.add_space(4.0);
            if data.catalog.keys.is_empty() {
                ui.label(weak(t!("install-key-no-keys")));
                return;
            }
            if logins.len() > 1 {
                ui.label(t!("install-key-login"));
                let current = logins.get(self.login).map(Login::label).unwrap_or_default();
                ComboBox::from_id_salt("install-key-login").selected_text(current).show_ui(ui, |ui| {
                    for (i, login) in logins.iter().enumerate() {
                        login_changed |= ui.selectable_value(&mut self.login, i, login.label()).changed();
                    }
                });
            }
            ui.label(t!("install-key-key"));
            ComboBox::from_id_salt("install-key-key").selected_text(self.key.clone().unwrap_or_default()).show_ui(ui, |ui| {
                for key in &data.catalog.keys {
                    ui.selectable_value(&mut self.key, Some(key.name.clone()), &key.name);
                }
            });
            let login = logins.get(self.login);
            match self.selection {
                Selection::Saved(_) if login.and_then(|login| login.key.as_deref()) != self.key.as_deref() => {
                    let user = login.map_or_else(ssh::local_user, |login| user_or_local(&login.user));
                    ui.checkbox(&mut self.use_key, t!("install-key-use", user = user));
                }
                Selection::Saved(_) => {}
                Selection::Config(_) => {
                    ui.label(weak(t!("install-key-config-note")).size(11.0));
                }
            }
            ui.add_space(4.0);
            install = ui.add_enabled(self.key.is_some(), egui::Button::new(t!("install-key-start"))).clicked();
        });
        if login_changed {
            self.pick_key(data, host);
        }
        install
    }
}

/// `user`, or the local user name if it's empty (as `ssh` does).
fn user_or_local(user: &str) -> String {
    if user.is_empty() { ssh::local_user() } else { user.to_string() }
}

/// A key is on `target`'s server now: if `login` is to use it, it does
/// from now on (saved in hosts.toml). What to tell.
pub fn key_installed(data: &mut SshData, key: &str, target: &str, login: Option<&LoginRef>) -> Result<String, String> {
    let Some(login) = login else { return Ok(t!("install-key-done", key = key, target = target)) };
    let not_set = || t!("install-key-not-set", key = key, target = target, host = &login.host);
    let Some(index) = data.catalog.saved.iter().position(|host| host.name == login.host) else { return Err(not_set()) };
    let mut host = data.catalog.saved[index].clone();
    if !host.set_login_key(login.index, &login.user, key) {
        return Err(not_set());
    }
    let user = user_or_local(&login.user);
    data.update_hosts(|saved| saved[index] = host)
        .map(|()| t!("install-key-used", key = key, target = target, user = &user, host = &login.host))
        .map_err(|err| format!("{}\n{err}", not_set()))
}

/// What was clicked in the host key view.
enum HostKeysClick {
    AskRemove,
    Remove,
    Cancel,
}

impl HostKeys {
    /// The entries for `host` the way connecting would look them up: its
    /// address and `UserKnownHostsFile` resolved through the catalog
    /// (`~/.ssh/config` included).
    fn new(data: &SshData, host: &Host, selection: Selection) -> Self {
        let (address, port, file) = match data.catalog.target(host) {
            Ok(target) => (target.host.clone(), target.port, known_hosts::file_for(&target)),
            Err(_) => (host.host.clone(), host.port, None),
        };
        let mut view = Self {
            selection,
            entry: known_hosts::entry_name(&address, port),
            host: address,
            port,
            file,
            entries: Ok(Vec::new()),
            confirm: false,
        };
        view.read();
        view
    }

    fn file_label(&self) -> String {
        self.file.as_deref().map_or_else(|| "known_hosts".to_string(), ssh::display_path)
    }

    fn read(&mut self) {
        self.entries = match &self.file {
            Some(file) => known_hosts::entries(file, &self.host, self.port)
                .map_err(|err| t!("common-file-unreadable", path = self.file_label(), err = err.to_string())),
            None => Err(t!("known-hosts-no-file")),
        };
    }

    /// Take the shown entries out of the file.
    fn remove(&mut self) -> Result<String, String> {
        let (Some(file), Ok(entries)) = (&self.file, &self.entries) else { return Err(t!("known-hosts-no-file")) };
        let result = known_hosts::remove(file, entries)
            .map(|()| t!("known-hosts-removed", entry = &self.entry, file = self.file_label()))
            .map_err(|err| t!("known-hosts-failed", file = self.file_label(), err = err.to_string()));
        self.confirm = false;
        self.read();
        result
    }

    fn show(&self, ui: &mut Ui) -> Option<HostKeysClick> {
        let mut click = None;
        ui.add_space(4.0);
        Frame::group(ui.style()).fill(theme::colors().row).inner_margin(Margin::same(8)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(t!("known-hosts-title", entry = &self.entry)).strong());
            ui.label(weak(self.file_label()).size(11.0));
            ui.add_space(4.0);
            let entries = match &self.entries {
                Ok(entries) => entries,
                Err(err) => {
                    ui.label(RichText::new(err).color(theme::colors().error));
                    return;
                }
            };
            if entries.is_empty() {
                ui.label(weak(t!("known-hosts-none")));
                return;
            }
            for entry in entries {
                ui.label(RichText::new(&entry.key_type).monospace());
                ui.add(egui::Label::new(RichText::new(&entry.fingerprint).monospace().size(11.0)).wrap());
                let names = match &entry.hosts {
                    Some(hosts) => t!("known-hosts-also", hosts = hosts),
                    None => t!("known-hosts-hashed"),
                };
                ui.label(weak(format!("{} · {names}", t!("known-hosts-line", line = entry.line + 1))).size(11.0));
                ui.add_space(4.0);
            }
            if self.confirm {
                ui.label(RichText::new(t!("known-hosts-confirm")).color(theme::colors().error));
                ui.horizontal_wrapped(|ui| {
                    let remove = RichText::new(t!("common-remove")).color(theme::colors().error);
                    if ui.button(remove).clicked() {
                        click = Some(HostKeysClick::Remove);
                    }
                    if ui.button(t!("common-no")).clicked() {
                        click = Some(HostKeysClick::Cancel);
                    }
                });
            } else if ui.button(t!("known-hosts-remove", count = entries.len())).clicked() {
                click = Some(HostKeysClick::AskRemove);
            }
        });
        click
    }
}

/// What a forward row in the form is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum RowKind {
    #[default]
    Local,
    Remote,
    /// `DynamicForward`: a SOCKS proxy here.
    Dynamic,
    /// `RemoteForward` without a target: a SOCKS proxy on the server.
    RemoteDynamic,
}

impl RowKind {
    const ALL: [RowKind; 4] = [RowKind::Local, RowKind::Remote, RowKind::Dynamic, RowKind::RemoteDynamic];

    fn of(forward: &Forward) -> Self {
        match (forward.kind(), &forward.target) {
            (ForwardKind::Local, _) => Self::Local,
            (ForwardKind::Dynamic, _) => Self::Dynamic,
            (ForwardKind::Remote, Some(_)) => Self::Remote,
            (ForwardKind::Remote, None) => Self::RemoteDynamic,
        }
    }

    /// The keyword it's saved under.
    fn forward_kind(self) -> ForwardKind {
        match self {
            Self::Local => ForwardKind::Local,
            Self::Remote | Self::RemoteDynamic => ForwardKind::Remote,
            Self::Dynamic => ForwardKind::Dynamic,
        }
    }

    fn has_target(self) -> bool {
        matches!(self, Self::Local | Self::Remote)
    }

    fn label(self) -> String {
        match self {
            Self::Local => t!("host-forward-local"),
            Self::Remote => t!("host-forward-remote"),
            Self::Dynamic => t!("host-forward-dynamic"),
            Self::RemoteDynamic => t!("host-forward-remote-dynamic"),
        }
    }

    fn hint(self) -> String {
        match self {
            Self::Local => t!("host-forward-local-hint"),
            Self::Remote => t!("host-forward-remote-hint"),
            Self::Dynamic => t!("host-forward-dynamic-hint"),
            Self::RemoteDynamic => t!("host-forward-remote-dynamic-hint"),
        }
    }

    fn listen_hint(self) -> String {
        match self {
            Self::Local => t!("host-local-listen-hint"),
            Self::Remote => t!("host-remote-listen-hint"),
            Self::Dynamic => t!("host-dynamic-listen-hint"),
            Self::RemoteDynamic => t!("host-remote-dynamic-listen-hint"),
        }
    }
}

/// A port forward as typed into the form.
#[derive(Clone, Default)]
struct ForwardRow {
    kind: RowKind,
    /// `[bind:]port` or a socket path.
    listen: String,
    /// `host:port` or a socket path; unused without a target.
    target: String,
}

impl ForwardRow {
    fn from_spec(kind: ForwardKind, spec: &str) -> Self {
        match Forward::parse(spec, kind) {
            Ok(forward) => Self {
                kind: RowKind::of(&forward),
                listen: forward.listen_spec(),
                target: forward.target.as_ref().map(Target::spec).unwrap_or_default(),
            },
            // Keep what's there, so saving reports what's wrong with it.
            Err(_) => {
                let spec = spec.trim();
                let (listen, target) = spec.split_once(char::is_whitespace).unwrap_or((spec, ""));
                let kind = match kind {
                    ForwardKind::Local => RowKind::Local,
                    ForwardKind::Dynamic => RowKind::Dynamic,
                    ForwardKind::Remote if target.trim().is_empty() => RowKind::RemoteDynamic,
                    ForwardKind::Remote => RowKind::Remote,
                };
                Self { kind, listen: listen.to_string(), target: target.trim().to_string() }
            }
        }
    }

    /// The target as it counts: none for the SOCKS kinds.
    fn target(&self) -> &str {
        if self.kind.has_target() { self.target.trim() } else { "" }
    }

    fn is_blank(&self) -> bool {
        self.listen.trim().is_empty() && self.target().is_empty()
    }
}

/// The folded-out options as typed; checked on saving.
#[derive(Clone, Default)]
struct Advanced {
    connect_timeout: String,
    alive_interval: String,
    alive_count_max: String,
    compression: bool,
    address_family: AddressFamily,
    proxy_command: String,
    /// `IdentityFile`s, one per line.
    identities: String,
    identities_only: bool,
    identity_agent: String,
    forward_agent: bool,
    /// `ForwardAgent`'s own socket (not `yes`), kept while the box stays
    /// ticked.
    forward_agent_socket: Option<String>,
    preferred_auth: String,
    host_key_check: HostKeyCheck,
    known_hosts: String,
    remote_command: String,
    /// `NAME=value`, one per line.
    set_env: String,
    /// Space-separated.
    send_env: String,
    kex: String,
    host_key_algorithms: String,
    ciphers: String,
    macs: String,
    /// The system the built-in commands build for; `None`: ask the host
    /// when connecting. Terminaal's own, not an ssh_config keyword.
    system: Option<Family>,
    /// Warning color for the host's tabs and terminals.
    color: ColorChoice,
    /// The host's own console theme, by name.
    theme: Option<String>,
}

/// A host's `color` as picked in the form.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum ColorChoice {
    #[default]
    None,
    /// Index into [`HOST_COLORS`].
    Named(usize),
    Custom([u8; 3]),
}

impl ColorChoice {
    fn parse(value: Option<&str>) -> Self {
        let Some(value) = value.map(str::trim).filter(|v| !v.is_empty()) else { return Self::None };
        if let Some(i) = HOST_COLORS.iter().position(|(name, _)| name.eq_ignore_ascii_case(value)) {
            return Self::Named(i);
        }
        match parse_host_color(value) {
            Some(rgb) => Self::Custom([rgb.r, rgb.g, rgb.b]),
            None => Self::None,
        }
    }

    /// As written to hosts.toml.
    fn spec(self) -> Option<String> {
        match self {
            Self::None => None,
            Self::Named(i) => Some(HOST_COLORS[i].0.to_string()),
            Self::Custom([r, g, b]) => Some(format!("#{r:02x}{g:02x}{b:02x}")),
        }
    }

    fn label(self) -> String {
        match self {
            Self::None => t!("adv-color-none"),
            Self::Named(i) => color_name(i),
            Self::Custom(_) => t!("adv-color-custom"),
        }
    }

    fn rgb(self) -> Option<[u8; 3]> {
        match self {
            Self::None => None,
            Self::Named(i) => {
                let rgb = HOST_COLORS[i].1;
                Some([rgb.r, rgb.g, rgb.b])
            }
            Self::Custom(rgb) => Some(rgb),
        }
    }
}

fn color_name(index: usize) -> String {
    match HOST_COLORS[index].0 {
        "red" => t!("adv-color-red"),
        "orange" => t!("adv-color-orange"),
        "yellow" => t!("adv-color-yellow"),
        "green" => t!("adv-color-green"),
        "blue" => t!("adv-color-blue"),
        _ => t!("adv-color-purple"),
    }
}

impl Advanced {
    fn from_host(host: &Host) -> Self {
        let options = &host.options;
        let number = |value: Option<u32>| value.map(|n| n.to_string()).unwrap_or_default();
        let text = |value: &Option<String>| value.clone().unwrap_or_default();
        let forward_agent = ForwardAgent::parse(options.forward_agent.as_deref());
        Self {
            connect_timeout: number(options.connect_timeout),
            alive_interval: number(options.server_alive_interval),
            alive_count_max: number(options.server_alive_count_max),
            compression: options.compression,
            address_family: options.address_family,
            proxy_command: text(&options.proxy_command),
            identities: host.identities.join("\n"),
            identities_only: host.identities_only,
            identity_agent: text(&host.identity_agent),
            forward_agent: forward_agent != ForwardAgent::Off,
            forward_agent_socket: match forward_agent {
                ForwardAgent::Socket(socket) => Some(socket),
                _ => None,
            },
            preferred_auth: text(&options.preferred_authentications),
            host_key_check: options.strict_host_key_checking,
            known_hosts: text(&options.user_known_hosts_file),
            remote_command: text(&options.remote_command),
            set_env: options.set_env.join("\n"),
            send_env: options.send_env.join(" "),
            kex: text(&options.kex_algorithms),
            host_key_algorithms: text(&options.host_key_algorithms),
            ciphers: text(&options.ciphers),
            macs: text(&options.macs),
            system: options.system.as_deref().and_then(Family::parse).filter(|family| *family != Family::Unknown),
            color: ColorChoice::parse(options.color.as_deref()),
            theme: options.theme.clone().filter(|name| !name.trim().is_empty()),
        }
    }

    /// How many options are set, for the fold-out's title.
    fn count_set(&self) -> usize {
        let texts = [
            &self.connect_timeout,
            &self.alive_interval,
            &self.alive_count_max,
            &self.proxy_command,
            &self.identities,
            &self.identity_agent,
            &self.preferred_auth,
            &self.known_hosts,
            &self.remote_command,
            &self.set_env,
            &self.send_env,
            &self.kex,
            &self.host_key_algorithms,
            &self.ciphers,
            &self.macs,
        ];
        texts.iter().filter(|text| !text.trim().is_empty()).count()
            + usize::from(self.compression)
            + usize::from(self.identities_only)
            + usize::from(self.forward_agent)
            + usize::from(self.address_family != AddressFamily::Any)
            + usize::from(self.host_key_check != HostKeyCheck::Ask)
            + usize::from(self.system.is_some())
            + usize::from(self.color != ColorChoice::None)
            + usize::from(self.theme.is_some())
    }
}

struct HostEditor {
    /// Tells this form's fold-outs apart from earlier forms', so each
    /// form opens those that have something set.
    id: u64,
    /// Index in the saved list while editing; `None` for a new host.
    original: Option<usize>,
    protocol: Protocol,
    name: String,
    host: String,
    port: String,
    /// 5250 only: TLS, code page, wide screens, device name.
    tls: bool,
    ccsid: u16,
    wide: bool,
    device: String,
    /// The default login first; never empty.
    logins: Vec<Login>,
    /// `ProxyJump`; empty for none.
    jump: String,
    forwards: Vec<ForwardRow>,
    syncs: Vec<SyncRow>,
    advanced: Advanced,
    error: Option<String>,
    focus_pending: bool,
}

impl HostEditor {
    fn new() -> Self {
        Self::from_host(&Host::new("", ""), None)
    }

    fn from_host(host: &Host, original: Option<usize>) -> Self {
        static NEXT_ID: AtomicU64 = AtomicU64::new(0);
        let options = &host.options;
        let forwards = [
            (ForwardKind::Local, &options.local_forward),
            (ForwardKind::Remote, &options.remote_forward),
            (ForwardKind::Dynamic, &options.dynamic_forward),
        ]
        .into_iter()
        .flat_map(|(kind, specs)| specs.iter().map(move |spec| ForwardRow::from_spec(kind, spec)))
        .collect();
        Self {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            original,
            protocol: host.protocol,
            name: host.name.clone(),
            host: host.host.clone(),
            port: host.port.to_string(),
            tls: host.tls,
            ccsid: host.ccsid.unwrap_or(tn5250::codepage::DEFAULT_CCSID),
            wide: host.wide,
            device: host.device.clone().unwrap_or_default(),
            logins: host.all_logins(),
            jump: host.jump().unwrap_or_default().to_string(),
            forwards,
            syncs: host.syncs.iter().map(SyncRow::from_pair).collect(),
            advanced: Advanced::from_host(host),
            error: None,
            focus_pending: true,
        }
    }

    /// The host the form describes, checked as far as that's possible
    /// without the rest of the catalog.
    fn to_host(&self, data: &SshData) -> Result<Host, String> {
        let host = self.host.trim();
        if host.is_empty() {
            return Err(t!("host-missing"));
        }
        if host.contains(char::is_whitespace) {
            return Err(t!("host-has-spaces"));
        }
        let port = self.port.trim().parse::<u16>().ok().filter(|&p| p > 0).ok_or_else(|| t!("host-bad-port"))?;
        let name = match self.name.trim() {
            "" => host.to_string(),
            name => name.to_string(),
        };
        if data.catalog.saved.iter().enumerate().any(|(i, h)| h.name == name && Some(i) != self.original) {
            return Err(t!("host-name-taken", name = &name));
        }
        if self.protocol == Protocol::Tn5250 {
            return self.to_tn5250_host(name, host, port);
        }

        let mut logins: Vec<Login> = Vec::new();
        for login in &self.logins {
            let user = login.user.trim();
            if user.contains(char::is_whitespace) || user.contains('@') {
                return Err(t!("host-bad-user"));
            }
            let login = Login { user: user.to_string(), key: login.key.clone() };
            if logins.contains(&login) {
                return Err(t!("host-login-twice", login = login.label()));
            }
            logins.push(login);
        }
        let default = if logins.is_empty() { Login::default() } else { logins.remove(0) };

        let advanced = &self.advanced;
        let jump = self.jump.trim();
        if jump == name {
            return Err(t!("host-jumps-itself"));
        }
        if !jump.is_empty() && !advanced.proxy_command.trim().is_empty() {
            return Err(t!("host-jump-and-proxy"));
        }

        let (mut local_forward, mut remote_forward, mut dynamic_forward) = (Vec::new(), Vec::new(), Vec::new());
        for (i, row) in self.forwards.iter().enumerate().filter(|(_, row)| !row.is_blank()) {
            let (listen, target) = (row.listen.trim(), row.target());
            if listen.is_empty() {
                return Err(t!("host-forward-missing-port", row = i + 1));
            }
            if row.kind.has_target() && target.is_empty() {
                return Err(t!("host-forward-missing-target", row = i + 1));
            }
            let spec = if target.is_empty() { listen.to_string() } else { format!("{listen} {target}") };
            let kind = row.kind.forward_kind();
            // Checked here already, so the message names the row.
            Forward::parse(&spec, kind).map_err(|err| t!("host-forward-invalid", row = i + 1, err = err))?;
            match kind {
                ForwardKind::Local => &mut local_forward,
                ForwardKind::Remote => &mut remote_forward,
                ForwardKind::Dynamic => &mut dynamic_forward,
            }
            .push(spec);
        }

        let mut syncs = Vec::new();
        for (i, row) in self.syncs.iter().enumerate().filter(|(_, row)| !row.is_blank()) {
            let pair = row.to_pair();
            pair.check().map_err(|err| t!("host-sync-invalid", row = i + 1, err = err))?;
            syncs.push(pair);
        }

        let options = Options {
            connect_timeout: number(&advanced.connect_timeout, &t!("adv-connect-timeout-name"))?,
            server_alive_interval: number(&advanced.alive_interval, &t!("adv-alive-interval-name"))?,
            server_alive_count_max: number(&advanced.alive_count_max, &t!("adv-alive-count-name"))?,
            compression: advanced.compression,
            address_family: advanced.address_family,
            proxy_command: text(&advanced.proxy_command),
            preferred_authentications: text(&advanced.preferred_auth),
            forward_agent: advanced
                .forward_agent
                .then(|| advanced.forward_agent_socket.clone().unwrap_or_else(|| "yes".into())),
            strict_host_key_checking: advanced.host_key_check,
            user_known_hosts_file: text(&advanced.known_hosts),
            remote_command: text(&advanced.remote_command),
            set_env: lines(&advanced.set_env),
            send_env: advanced.send_env.split_whitespace().map(str::to_string).collect(),
            local_forward,
            remote_forward,
            dynamic_forward,
            kex_algorithms: text(&advanced.kex),
            host_key_algorithms: text(&advanced.host_key_algorithms),
            ciphers: text(&advanced.ciphers),
            macs: text(&advanced.macs),
            system: advanced.system.map(|family| family.key().to_string()),
            color: advanced.color.spec(),
            theme: advanced.theme.clone(),
        };
        Ok(Host {
            name,
            host: host.to_string(),
            port,
            protocol: Protocol::Ssh,
            tls: false,
            ccsid: None,
            wide: false,
            device: None,
            user: default.user,
            key: default.key,
            identities: lines(&advanced.identities),
            identities_only: advanced.identities_only,
            identity_agent: text(&advanced.identity_agent),
            proxy_jump: Some(jump.to_string()).filter(|j| !j.is_empty()),
            options,
            logins,
            syncs,
        })
    }
}

impl HostEditor {
    /// An IBM i host: none of the SSH settings, only the 5250 ones and the
    /// look.
    fn to_tn5250_host(&self, name: String, host: &str, port: u16) -> Result<Host, String> {
        let device = self.device.trim().to_uppercase();
        if !device.is_empty() && !ssh::valid_device_name(&device) {
            return Err(t!("host-bad-device", name = &name));
        }
        let mut entry = Host::new(name, host);
        entry.port = port;
        entry.protocol = Protocol::Tn5250;
        entry.tls = self.tls;
        entry.ccsid = Some(self.ccsid).filter(|&ccsid| ccsid != tn5250::codepage::DEFAULT_CCSID);
        entry.wide = self.wide;
        entry.device = Some(device).filter(|device| !device.is_empty());
        entry.options.color = self.advanced.color.spec();
        entry.options.theme = self.advanced.theme.clone();
        Ok(entry)
    }

    /// Switch between SSH and 5250, the port along with it if it was the
    /// other one's default.
    fn set_protocol(&mut self, protocol: Protocol) {
        if protocol == self.protocol {
            return;
        }
        let port = self.port.trim();
        self.port = match protocol {
            Protocol::Tn5250 if port.is_empty() || port == "22" => tn5250_port(self.tls).to_string(),
            Protocol::Ssh if port == tn5250::PORT.to_string() || port == tn5250::TLS_PORT.to_string() => "22".to_string(),
            _ => self.port.clone(),
        };
        self.protocol = protocol;
    }
}

fn tn5250_port(tls: bool) -> u16 {
    if tls { tn5250::TLS_PORT } else { tn5250::PORT }
}

/// A code page as the form lists it: number and country.
fn ccsid_label(ccsid: u16) -> String {
    let country = match ccsid {
        37 | 1140 => t!("ccsid-us"),
        273 | 1141 => t!("ccsid-germany"),
        277 | 1142 => t!("ccsid-denmark"),
        278 | 1143 => t!("ccsid-sweden"),
        280 | 1144 => t!("ccsid-italy"),
        284 | 1145 => t!("ccsid-spain"),
        285 | 1146 => t!("ccsid-uk"),
        297 | 1147 => t!("ccsid-france"),
        500 | 1148 => t!("ccsid-international"),
        871 | 1149 => t!("ccsid-iceland"),
        _ => String::new(),
    };
    if ccsid >= 1140 {
        t!("ccsid-entry-euro", ccsid = ccsid, country = country)
    } else {
        t!("ccsid-entry", ccsid = ccsid, country = country)
    }
}

/// Empty: unset.
fn number(value: &str, label: &str) -> Result<Option<u32>, String> {
    match value.trim() {
        "" => Ok(None),
        value => value.parse().map(Some).map_err(|_| t!("host-not-a-number", label = label, value = value)),
    }
}

fn text(value: &str) -> Option<String> {
    Some(value.trim().to_string()).filter(|v| !v.is_empty())
}

fn lines(value: &str) -> Vec<String> {
    value.lines().map(str::trim).filter(|line| !line.is_empty()).map(str::to_string).collect()
}

/// Address, plus the jump host if there is one.
fn subtitle(host: &Host) -> String {
    if host.is_tn5250() {
        let tls = if host.tls { " · TLS" } else { "" };
        return format!("{}:{}{tls}", host.host, host.port);
    }
    match host.jump() {
        Some(jump) => t!("ssh-via", address = host.address(), jump = jump),
        None => host.address(),
    }
}

/// The default login's key, and how many more logins there are; for an
/// IBM i, that it is one.
fn badge(host: &Host) -> Option<String> {
    if host.is_tn5250() {
        return Some(t!("host-tn5250-badge"));
    }
    match (&host.key, host.logins.len()) {
        (Some(key), 0) => Some(key.clone()),
        (Some(key), more) => Some(format!("{key} +{more}")),
        (None, 0) => None,
        (None, more) => Some(t!("ssh-more-logins", count = more)),
    }
}

impl SshPanel {
    pub fn new(data: &SshData) -> Self {
        let selected = if !data.catalog.saved.is_empty() {
            Some(Selection::Saved(0))
        } else if !data.catalog.config.is_empty() {
            Some(Selection::Config(0))
        } else {
            None
        };
        Self {
            selected,
            editor: None,
            confirm_delete: None,
            host_keys: None,
            install: None,
            status: None,
            theme_names: Vec::new(),
        }
    }

    /// The themes a host can pick, after they were (re)loaded.
    pub fn set_theme_names(&mut self, names: Vec<String>) {
        self.theme_names = names;
    }

    pub fn report(&mut self, result: Result<String, String>) {
        self.status = Some(Status::from_result(result));
    }

    /// Show or hide the host key view for `host` -- one of it and the
    /// install view at a time.
    fn toggle_host_keys(&mut self, data: &SshData, host: &Host, selection: Selection) {
        self.host_keys = match &self.host_keys {
            Some(view) if view.selection == selection => None,
            _ => Some(HostKeys::new(data, host, selection)),
        };
        self.install = None;
    }

    /// Show or hide the view that puts a key on `host`'s server.
    fn toggle_install(&mut self, data: &SshData, host: &Host, selection: Selection) {
        self.install = match &self.install {
            Some(view) if view.selection == selection => None,
            _ => Some(InstallView::new(data, host, selection)),
        };
        self.host_keys = None;
    }

    /// The install view, if it's open for `selection`.
    fn install_ui(&mut self, ui: &mut Ui, data: &SshData, host: &Host, selection: Selection, actions: &mut Vec<SidebarAction>) {
        let Some(view) = self.install.as_mut().filter(|view| view.selection == selection) else { return };
        if !view.show(ui, data, host) {
            return;
        }
        match view.request(data, host) {
            Ok(request) => {
                actions.push(SidebarAction::InstallKey(Box::new(request)));
                self.install = None;
            }
            Err(err) => self.report(Err(err)),
        }
    }

    /// The host key view, if it's open for `selection`.
    fn host_keys_ui(&mut self, ui: &mut Ui, selection: Selection) {
        let Some(view) = self.host_keys.as_mut().filter(|view| view.selection == selection) else { return };
        match view.show(ui) {
            Some(HostKeysClick::AskRemove) => view.confirm = true,
            Some(HostKeysClick::Cancel) => view.confirm = false,
            Some(HostKeysClick::Remove) => {
                let result = view.remove();
                self.report(result);
            }
            None => {}
        }
    }

    /// Open a tab to `host`, logged in with its login number `login`.
    fn connect(&mut self, data: &SshData, host: &Host, login: usize, actions: &mut Vec<SidebarAction>) {
        if host.is_tn5250() {
            match host.tn5250_target() {
                Ok(target) => actions.push(SidebarAction::Connect5250(Box::new(target))),
                Err(err) => self.report(Err(err)),
            }
            return;
        }
        let Some(host) = host.with_login(login) else { return };
        match data.catalog.target(&host) {
            Ok(target) => actions.push(SidebarAction::Connect(Box::new(target))),
            Err(err) => self.report(Err(err)),
        }
    }

    pub fn show(&mut self, ui: &mut Ui, data: &mut SshData, forwards: Option<&TabForwards>, actions: &mut Vec<SidebarAction>) {
        let mut clicked = None;
        if let Some(forwards) = forwards {
            forwards_status(ui, forwards, actions);
            ui.add_space(18.0);
        }

        section_title(ui, &t!("ssh-saved-hosts"));
        if let Some(err) = data.hosts_error.clone() {
            ui.label(RichText::new(err).color(theme::colors().error));
            if ui.button(t!("common-reload")).clicked() {
                data.reload();
            }
        }
        let saved = data.catalog.saved.clone();
        for (i, host) in saved.iter().enumerate() {
            let selected = self.selected == Some(Selection::Saved(i));
            let badge = badge(host);
            let row = list_row(ui, &host.name, &subtitle(host), selected, badge.as_deref(), &t!("ssh-double-click-connects"));
            if row.double_clicked() {
                self.connect(data, host, 0, actions);
            }
            if row.clicked() {
                clicked = Some(Selection::Saved(i));
            }
        }
        if saved.is_empty() && data.hosts_error.is_none() && self.editor.is_none() {
            ui.label(weak(t!("ssh-no-hosts")));
        }
        if let Some(Selection::Saved(i)) = self.selected
            && let Some(host) = saved.get(i)
            && self.editor.is_none()
        {
            self.saved_host_buttons(ui, data, i, host, actions);
            self.host_keys_ui(ui, Selection::Saved(i));
            self.install_ui(ui, data, host, Selection::Saved(i), actions);
        }

        ui.add_space(4.0);
        if self.editor.is_some() {
            self.editor_form(ui, data);
        } else if data.hosts_error.is_none() && ui.button(t!("ssh-add-host")).clicked() {
            self.editor = Some(HostEditor::new());
            self.confirm_delete = None;
            self.status = None;
        }

        let mut adopt = None;
        let config = data.catalog.config.clone();
        if !config.is_empty() {
            ui.add_space(18.0);
            section_title(ui, &t!("ssh-from-config"));
            for (i, host) in config.iter().enumerate() {
                let selected = self.selected == Some(Selection::Config(i));
                let row = list_row(ui, &host.name, &subtitle(host), selected, None, &t!("ssh-double-click-connects"));
                if row.double_clicked() {
                    self.connect(data, host, 0, actions);
                }
                if row.clicked() {
                    clicked = Some(Selection::Config(i));
                }
            }
            if let Some(Selection::Config(i)) = self.selected
                && let Some(host) = config.get(i)
            {
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    if ui.button(t!("ssh-connect")).clicked() {
                        self.connect(data, host, 0, actions);
                    }
                    let enabled = data.hosts_error.is_none() && self.editor.is_none();
                    let copy = ui.add_enabled(enabled, egui::Button::new(t!("ssh-adopt")));
                    if copy.on_hover_text(t!("ssh-adopt-hint")).clicked() {
                        adopt = Some(host.clone());
                    }
                    if ui.button(t!("known-hosts-button")).on_hover_text(t!("known-hosts-button-hint")).clicked() {
                        self.toggle_host_keys(data, host, Selection::Config(i));
                    }
                    if ui.button(t!("install-key-button")).on_hover_text(t!("install-key-button-hint")).clicked() {
                        self.toggle_install(data, host, Selection::Config(i));
                    }
                });
                self.host_keys_ui(ui, Selection::Config(i));
                self.install_ui(ui, data, host, Selection::Config(i), actions);
            }
        }

        if let Some(selection) = clicked
            && self.selected != Some(selection)
        {
            self.selected = Some(selection);
            self.confirm_delete = None;
            self.host_keys = None;
            self.install = None;
            self.status = None;
        }
        if let Some(host) = adopt {
            self.editor = Some(HostEditor::from_host(&host, None));
            self.status = None;
        }

        if let Some(status) = &self.status {
            ui.add_space(8.0);
            status.show(ui);
        }
        ui.add_space(14.0);
        ui.label(weak(t!("ssh-secrets-note")).size(11.0));
    }

    fn saved_host_buttons(
        &mut self,
        ui: &mut Ui,
        data: &mut SshData,
        index: usize,
        host: &Host,
        actions: &mut Vec<SidebarAction>,
    ) {
        let confirming = self.confirm_delete == Some(index);
        let logins = host.all_logins();
        let mut connect = None;
        let (mut edit, mut ask_delete, mut delete, mut cancel_delete) = (false, false, false, false);
        let (mut show_keys, mut show_install) = (false, false);
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            if logins.len() == 1 {
                if ui.button(t!("ssh-connect")).clicked() {
                    connect = Some(0);
                }
            } else {
                // One button per login; the first is the default one.
                for (i, login) in logins.iter().enumerate() {
                    let user = if login.user.is_empty() { ssh::local_user() } else { login.user.clone() };
                    let button = ui.button(format!("▶  {user}")).on_hover_text(t!("ssh-connect-as", login = login.label()));
                    if button.clicked() {
                        connect = Some(i);
                    }
                }
            }
            if confirming {
                delete = ui.button(RichText::new(t!("common-delete")).color(theme::colors().error)).clicked();
                cancel_delete = ui.button(t!("common-no")).clicked();
            } else {
                edit = ui.button("✏").on_hover_text(t!("common-edit")).clicked();
                ask_delete = ui.button("🗑").on_hover_text(t!("common-delete")).clicked();
            }
            // An IBM i has no SSH host key, nor keys to log in with.
            if !host.is_tn5250() {
                show_keys = ui.button(t!("known-hosts-button")).on_hover_text(t!("known-hosts-button-hint")).clicked();
                show_install = ui.button(t!("install-key-button")).on_hover_text(t!("install-key-button-hint")).clicked();
            }
        });
        if show_keys {
            self.toggle_host_keys(data, host, Selection::Saved(index));
        }
        if show_install {
            self.toggle_install(data, host, Selection::Saved(index));
        }

        if let Some(login) = connect {
            self.connect(data, host, login, actions);
        }
        if edit {
            self.editor = Some(HostEditor::from_host(host, Some(index)));
            self.host_keys = None;
            self.install = None;
            self.status = None;
        }
        if ask_delete {
            self.confirm_delete = Some(index);
        }
        if cancel_delete {
            self.confirm_delete = None;
        }
        if delete {
            self.confirm_delete = None;
            let jumping: Vec<&str> = data
                .catalog
                .saved
                .iter()
                .filter(|h| h.jump().is_some_and(|j| j.split(',').any(|hop| hop.trim() == host.name)))
                .map(|h| h.name.as_str())
                .collect();
            if !jumping.is_empty() {
                let message = t!("ssh-is-jump-host", name = &host.name, hosts = jumping.join(", "));
                self.report(Err(message));
                return;
            }
            let result = data
                .update_hosts(|saved| {
                    saved.remove(index);
                })
                .map(|()| t!("common-deleted", name = &host.name));
            if result.is_ok() {
                self.selected = None;
            }
            self.report(result);
        }
    }

    fn editor_form(&mut self, ui: &mut Ui, data: &mut SshData) {
        let key_names: Vec<String> = data.catalog.keys.iter().map(|k| k.name.clone()).collect();
        let mut host_names: Vec<String> = Vec::new();
        // Only SSH hosts can be jumped through.
        for host in data.catalog.saved.iter().chain(&data.catalog.config).filter(|host| !host.is_tn5250()) {
            if !host_names.contains(&host.name) {
                host_names.push(host.name.clone());
            }
        }

        let Some(editor) = self.editor.as_mut() else { return };
        let (mut save, mut cancel) = (false, false);
        Frame::group(ui.style()).fill(theme::colors().row).inner_margin(Margin::same(10)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(if editor.original.is_some() { t!("host-edit") } else { t!("host-new") }).strong());
            ui.add_space(2.0);

            ui.horizontal_wrapped(|ui| {
                let mut protocol = editor.protocol;
                ui.selectable_value(&mut protocol, Protocol::Ssh, "SSH");
                ui.selectable_value(&mut protocol, Protocol::Tn5250, t!("host-protocol-tn5250"))
                    .on_hover_text(t!("host-protocol-tn5250-hint"));
                editor.set_protocol(protocol);
            });

            let host = text_field(ui, "Host", &mut editor.host, &t!("host-host-hint"));
            if editor.focus_pending {
                host.request_focus();
                editor.focus_pending = false;
            }
            text_field(ui, &t!("host-name-optional"), &mut editor.name, &t!("host-name-hint"));
            let tn5250 = editor.protocol == Protocol::Tn5250;
            let port_hint = if tn5250 { tn5250_port(editor.tls).to_string() } else { "22".to_string() };
            text_field(ui, "Port", &mut editor.port, &port_hint);
            if tn5250 {
                tn5250_ui(ui, editor, &self.theme_names);
            }

            if !tn5250 {
                ssh_ui(ui, editor, &key_names, &host_names, &self.theme_names);
            }

            if let Some(err) = &editor.error {
                ui.label(RichText::new(err).color(theme::colors().error));
            }
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                save = ui.button(t!("common-save")).clicked();
                cancel = ui.button(t!("common-cancel")).clicked();
            });
        });

        if cancel {
            self.editor = None;
        } else if save {
            match self.commit(data) {
                Ok(message) => {
                    self.editor = None;
                    self.report(Ok(message));
                }
                Err(err) => {
                    if let Some(editor) = self.editor.as_mut() {
                        editor.error = Some(err);
                    }
                }
            }
        }
    }

    /// Validate the editor's contents and save them to `hosts.toml`.
    fn commit(&mut self, data: &mut SshData) -> Result<String, String> {
        let editor = self.editor.as_ref().ok_or_else(|| t!("host-no-host-open"))?;
        let entry = editor.to_host(data)?;

        let mut hosts = data.catalog.saved.clone();
        let index = match editor.original {
            Some(i) if i < hosts.len() => {
                hosts[i] = entry.clone();
                i
            }
            _ => {
                hosts.push(entry.clone());
                hosts.len() - 1
            }
        };
        // Catch unknown keys, bad jump specs, jump loops and invalid options
        // -- for every login -- before saving.
        let catalog = Catalog { saved: hosts.clone(), ..data.catalog.clone() };
        if entry.is_tn5250() {
            entry.tn5250_target()?;
            // A host others jump through has to stay SSH.
            if let Some(jumping) = editor.original.and_then(|i| data.catalog.saved.get(i)).and_then(|old| {
                hosts.iter().find(|h| h.jump().is_some_and(|j| j.split(',').any(|hop| hop.trim() == old.name)))
            }) {
                return Err(t!("ssh-is-jump-host", name = &entry.name, hosts = &jumping.name));
            }
        } else {
            for login in 0..entry.all_logins().len() {
                catalog.target(&entry.with_login(login).expect("login exists"))?;
            }
        }

        let name = entry.name.clone();
        data.update_hosts(|saved| *saved = hosts)?;
        self.selected = Some(Selection::Saved(index));
        Ok(t!("common-saved", name = &name))
    }
}

/// The active tab's port forwards: how each is doing, and a button to
/// pause it, start it or try again.
fn forwards_status(ui: &mut Ui, tab: &TabForwards, actions: &mut Vec<SidebarAction>) {
    section_title(ui, &t!("fwd-title", tab = &tab.label));
    for (i, forward) in tab.forwards.iter().enumerate() {
        Frame::new().fill(theme::colors().row).corner_radius(CornerRadius::same(4)).inner_margin(Margin::symmetric(8, 6)).show(
            ui,
            |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let kind = if forward.remote { t!("host-forward-remote") } else { t!("host-forward-local") };
                    ui.label(weak(kind).size(11.0));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let (label, enable) = match forward.state {
                            ForwardState::Active | ForwardState::Starting => (t!("fwd-pause"), false),
                            ForwardState::Paused => (t!("fwd-start"), true),
                            ForwardState::Failed(_) => (t!("fwd-retry"), true),
                        };
                        if ui.small_button(label).clicked() {
                            actions.push(SidebarAction::SetForward(i, enable));
                        }
                    });
                });
                ui.add(egui::Label::new(RichText::new(&forward.label).monospace().size(12.0)).wrap());
                let (text, color) = match &forward.state {
                    ForwardState::Active => (t!("fwd-active"), theme::colors().success),
                    ForwardState::Starting => (t!("fwd-starting"), theme::colors().text_weak),
                    ForwardState::Paused => (t!("fwd-paused"), theme::colors().text_weak),
                    ForwardState::Failed(err) => (t!("fwd-failed", err = err.as_str()), theme::colors().error),
                };
                ui.add(egui::Label::new(RichText::new(text).size(11.0).color(color)).wrap());
            },
        );
        ui.add_space(2.0);
    }
    if tab.forwards.iter().any(|forward| forward.remote && forward.state == ForwardState::Paused) {
        ui.label(weak(t!("fwd-remote-paused-note")).size(11.0));
    }
}

/// The host's logins, each a user name and a key; the first is the
/// default (double click, jump host use).
fn logins_ui(ui: &mut Ui, editor: &mut HostEditor, key_names: &[String]) {
    ui.label(weak(t!("host-login")));
    // "Automatic" means the host's `IdentityFile`s if it has any.
    let auto = if editor.advanced.identities.trim().is_empty() { t!("ssh-auto-key") } else { t!("ssh-files-key") };
    let (id, count) = (editor.id, editor.logins.len());
    let (mut remove, mut promote) = (None, None);
    for (i, login) in editor.logins.iter_mut().enumerate() {
        Frame::new().fill(theme::colors().bg).corner_radius(CornerRadius::same(4)).inner_margin(Margin::same(6)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            if count > 1 {
                ui.horizontal(|ui| {
                    ui.label(weak(if i == 0 { t!("common-default") } else { t!("host-login-more", index = i) }).size(11.0));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.small_button("🗑").on_hover_text(t!("host-remove-login")).clicked() {
                            remove = Some(i);
                        }
                        let make_default = t!("host-make-default-login");
                        if i > 0 && ui.small_button("★").on_hover_text(make_default).clicked() {
                            promote = Some(i);
                        }
                    });
                });
            }
            ui.add(
                TextEdit::singleline(&mut login.user)
                    .desired_width(f32::INFINITY)
                    .hint_text(t!("host-user-hint", user = ssh::local_user())),
            );
            let selected = login.key.clone().unwrap_or_else(|| auto.clone());
            ComboBox::from_id_salt(("ssh-login-key", id, i)).width(ui.available_width()).selected_text(selected).show_ui(
                ui,
                |ui| {
                    ui.selectable_value(&mut login.key, None, auto.as_str());
                    for name in key_names {
                        ui.selectable_value(&mut login.key, Some(name.clone()), name);
                    }
                },
            );
        });
        ui.add_space(2.0);
    }
    if let Some(i) = remove {
        editor.logins.remove(i);
    }
    if let Some(i) = promote {
        let login = editor.logins.remove(i);
        editor.logins.insert(0, login);
    }
    let more = ui.button(t!("host-add-login")).on_hover_text(t!("host-add-login-hint"));
    if more.clicked() {
        editor.logins.push(Login::default());
    }
    if key_names.is_empty() {
        ui.label(weak(t!("host-keys-hint")).size(11.0));
    }
}

fn forwards_ui(ui: &mut Ui, editor: &mut HostEditor) {
    let count = editor.forwards.iter().filter(|row| !row.is_blank()).count();
    let title = t!("host-forwards", count = count);
    let id = editor.id;
    CollapsingHeader::new(title).id_salt(("ssh-forwards", id)).default_open(count > 0).show(ui, |ui| {
        let mut remove = None;
        for (i, row) in editor.forwards.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                ComboBox::from_id_salt(("ssh-forward-kind", id, i))
                    .width(140.0)
                    .selected_text(row.kind.label())
                    .show_ui(ui, |ui| {
                        for kind in RowKind::ALL {
                            ui.selectable_value(&mut row.kind, kind, kind.label()).on_hover_text(kind.hint());
                        }
                    });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.small_button("🗑").on_hover_text(t!("host-remove-forward")).clicked() {
                        remove = Some(i);
                    }
                });
            });
            ui.add(TextEdit::singleline(&mut row.listen).desired_width(f32::INFINITY).hint_text(row.kind.listen_hint()));
            if row.kind.has_target() {
                let target_hint =
                    if row.kind == RowKind::Remote { t!("host-remote-target-hint") } else { t!("host-local-target-hint") };
                ui.add(TextEdit::singleline(&mut row.target).desired_width(f32::INFINITY).hint_text(target_hint));
            }
            ui.add_space(4.0);
        }
        if let Some(i) = remove {
            editor.forwards.remove(i);
        }
        if ui.button(t!("host-add-forward")).clicked() {
            editor.forwards.push(ForwardRow::default());
        }
        ui.label(weak(t!("host-forwards-note")).size(11.0));
    });
}

/// A synced folder pair as typed into the form.
#[derive(Clone, Debug, Default)]
struct SyncRow {
    local: String,
    remote: String,
    direction: SyncDirection,
    delete_remote: bool,
    delete_local: bool,
    live: bool,
    /// Patterns separated by commas.
    exclude: String,
}

impl SyncRow {
    fn from_pair(pair: &SyncPair) -> Self {
        Self {
            local: pair.local.clone(),
            remote: pair.remote.clone(),
            direction: pair.direction,
            delete_remote: pair.delete_remote,
            delete_local: pair.delete_local,
            live: pair.live,
            exclude: pair.exclude.join(", "),
        }
    }

    /// Deletions only where the direction lets them through.
    fn to_pair(&self) -> SyncPair {
        SyncPair {
            local: self.local.trim().to_string(),
            remote: self.remote.trim().to_string(),
            direction: self.direction,
            delete_remote: self.delete_remote && self.direction.up(),
            delete_local: self.delete_local && self.direction.down(),
            live: self.live,
            exclude: self.exclude.split(',').map(str::trim).filter(|p| !p.is_empty()).map(str::to_string).collect(),
        }
    }

    fn is_blank(&self) -> bool {
        self.local.trim().is_empty() && self.remote.trim().is_empty()
    }
}

fn syncs_ui(ui: &mut Ui, editor: &mut HostEditor) {
    let count = editor.syncs.iter().filter(|row| !row.is_blank()).count();
    let id = editor.id;
    CollapsingHeader::new(t!("host-syncs", count = count)).id_salt(("ssh-syncs", id)).default_open(count > 0).show(ui, |ui| {
        let mut remove = None;
        for (i, row) in editor.syncs.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                ComboBox::from_id_salt(("ssh-sync-direction", id, i))
                    .width(160.0)
                    .selected_text(format!("{} {}", row.direction.arrow(), row.direction.label()))
                    .show_ui(ui, |ui| {
                        for direction in SyncDirection::ALL {
                            ui.selectable_value(&mut row.direction, direction, format!("{} {}", direction.arrow(), direction.label()));
                        }
                    });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.small_button("🗑").on_hover_text(t!("host-sync-remove")).clicked() {
                        remove = Some(i);
                    }
                });
            });
            text_field(ui, &t!("host-sync-local"), &mut row.local, "~/Projects/site");
            text_field(ui, &t!("host-sync-remote"), &mut row.remote, &t!("host-sync-remote-hint"));
            ui.checkbox(&mut row.live, t!("host-sync-live")).on_hover_text(t!("host-sync-live-hint"));
            if row.direction.up() {
                ui.checkbox(&mut row.delete_remote, t!("host-sync-delete-remote")).on_hover_text(t!("host-sync-delete-hint"));
            }
            if row.direction.down() {
                ui.checkbox(&mut row.delete_local, t!("host-sync-delete-local")).on_hover_text(t!("host-sync-delete-hint"));
            }
            text_field(ui, &t!("host-sync-exclude"), &mut row.exclude, ".git, node_modules, *.tmp");
            ui.add_space(4.0);
        }
        if let Some(i) = remove {
            editor.syncs.remove(i);
        }
        if ui.button(t!("host-sync-add")).clicked() {
            editor.syncs.push(SyncRow::default());
        }
        ui.label(weak(t!("host-syncs-note")).size(11.0));
    });
}

/// Everything else, grouped; the ssh_config keyword next to each label.
fn advanced_ui(ui: &mut Ui, editor: &mut HostEditor, theme_names: &[String]) {
    let count = editor.advanced.count_set();
    let title = t!("host-advanced", count = count);
    let id = editor.id;
    let a = &mut editor.advanced;
    let default = t!("common-default");
    CollapsingHeader::new(title).id_salt(("ssh-advanced", id)).default_open(count > 0).show(ui, |ui| {
        group(ui, &t!("adv-connection"));
        option_field(ui, &t!("adv-connect-timeout"), "ConnectTimeout", &mut a.connect_timeout, "10");
        option_field(ui, &t!("adv-alive-interval"), "ServerAliveInterval", &mut a.alive_interval, "30");
        option_field(ui, &t!("adv-alive-count"), "ServerAliveCountMax", &mut a.alive_count_max, "3");
        ui.checkbox(&mut a.compression, t!("adv-compression")).on_hover_text(t!("adv-compression-hint"));
        option_label(ui, &t!("adv-address-family"), "AddressFamily");
        ComboBox::from_id_salt(("ssh-family", id)).width(ui.available_width()).selected_text(a.address_family.label()).show_ui(
            ui,
            |ui| {
                for family in AddressFamily::ALL {
                    ui.selectable_value(&mut a.address_family, family, family.label());
                }
            },
        );
        option_field(ui, &t!("adv-proxy-command"), "ProxyCommand", &mut a.proxy_command, &t!("adv-proxy-command-hint"));

        group(ui, &t!("adv-auth"));
        option_label(ui, &t!("adv-identity-files"), "IdentityFile");
        ui.add(TextEdit::multiline(&mut a.identities).desired_rows(2).desired_width(f32::INFINITY).hint_text("~/.ssh/id_ed25519"));
        ui.label(weak(t!("adv-identity-files-note")).size(11.0));
        ui.checkbox(&mut a.identities_only, t!("adv-identities-only")).on_hover_text(t!("adv-identities-only-hint"));
        option_field(ui, &t!("adv-agent-socket"), "IdentityAgent", &mut a.identity_agent, &t!("adv-agent-socket-hint"));
        ui.checkbox(&mut a.forward_agent, t!("adv-forward-agent")).on_hover_text(t!("adv-forward-agent-hint"));
        if let Some(socket) = a.forward_agent_socket.as_ref().filter(|_| a.forward_agent) {
            ui.label(weak(t!("adv-forward-agent-socket", socket = socket)).size(11.0));
        }
        option_field(
            ui,
            &t!("adv-methods"),
            "PreferredAuthentications",
            &mut a.preferred_auth,
            "publickey,keyboard-interactive,password",
        );

        group(ui, &t!("adv-host-key"));
        option_label(ui, &t!("adv-unknown-host-keys"), "StrictHostKeyChecking");
        ComboBox::from_id_salt(("ssh-host-key-check", id))
            .width(ui.available_width())
            .selected_text(a.host_key_check.label())
            .show_ui(ui, |ui| {
                for check in HostKeyCheck::ALL {
                    ui.selectable_value(&mut a.host_key_check, check, check.label());
                }
            });
        ui.label(weak(t!("adv-changed-host-key-note")).size(11.0));
        option_field(ui, &t!("adv-known-hosts-file"), "UserKnownHostsFile", &mut a.known_hosts, "~/.ssh/known_hosts");

        group(ui, &t!("adv-session"));
        option_field(ui, &t!("adv-remote-command"), "RemoteCommand", &mut a.remote_command, &t!("adv-remote-command-hint"));
        option_label(ui, &t!("adv-set-env"), "SetEnv");
        ui.add(
            TextEdit::multiline(&mut a.set_env).desired_rows(2).desired_width(f32::INFINITY).hint_text(t!("adv-set-env-hint")),
        );
        option_field(ui, &t!("adv-send-env"), "SendEnv", &mut a.send_env, "LANG LC_*");
        ui.label(weak(t!("adv-env-note")).size(11.0));
        ui.add_space(4.0);
        ui.label(weak(t!("adv-system"))).on_hover_text(t!("adv-system-hint"));
        let selected = a.system.unwrap_or(Family::Unknown);
        ComboBox::from_id_salt(("ssh-system", id)).width(ui.available_width()).selected_text(selected.label()).show_ui(
            ui,
            |ui| {
                for family in Family::ALL {
                    let value = (family != Family::Unknown).then_some(family);
                    ui.selectable_value(&mut a.system, value, family.label());
                }
            },
        );

        group(ui, &t!("adv-look"));
        look_ui(ui, a, id, theme_names);

        group(ui, &t!("adv-algorithms"));
        option_field(ui, &t!("adv-kex"), "KexAlgorithms", &mut a.kex, &default);
        option_field(ui, &t!("adv-host-key-types"), "HostKeyAlgorithms", &mut a.host_key_algorithms, &default);
        option_field(ui, &t!("adv-ciphers"), "Ciphers", &mut a.ciphers, &default);
        option_field(ui, &t!("adv-macs"), "MACs", &mut a.macs, &default);
        ui.label(weak(t!("adv-algorithms-note")).size(11.0));
    });
}

/// The parts of the form only an SSH host has: logins, jump host,
/// forwards, synced folders, the advanced options.
fn ssh_ui(ui: &mut Ui, editor: &mut HostEditor, key_names: &[String], host_names: &[String], theme_names: &[String]) {
    ui.add_space(4.0);
    logins_ui(ui, editor, key_names);

    ui.add_space(4.0);
    ui.label(weak(t!("host-jump")));
    let own_name = if editor.name.trim().is_empty() { editor.host.trim() } else { editor.name.trim() }.to_string();
    let none = t!("host-jump-none");
    let selected = if editor.jump.is_empty() { none.clone() } else { editor.jump.clone() };
    ComboBox::from_id_salt(("ssh-host-jump", editor.id))
        .width(ui.available_width())
        .selected_text(selected)
        .show_ui(ui, |ui| {
            ui.selectable_value(&mut editor.jump, String::new(), none);
            if !editor.jump.is_empty() && !host_names.contains(&editor.jump) {
                let current = editor.jump.clone();
                ui.selectable_value(&mut editor.jump, current.clone(), current);
            }
            for name in host_names.iter().filter(|n| **n != own_name) {
                ui.selectable_value(&mut editor.jump, name.clone(), name);
            }
        });

    ui.add_space(4.0);
    forwards_ui(ui, editor);
    syncs_ui(ui, editor);
    advanced_ui(ui, editor, theme_names);
}

/// The IBM i settings: TLS, code page, wide screens, device name, look.
fn tn5250_ui(ui: &mut Ui, editor: &mut HostEditor, theme_names: &[String]) {
    let tls = editor.tls;
    ui.checkbox(&mut editor.tls, t!("host-tn5250-tls")).on_hover_text(t!("host-tn5250-tls-hint"));
    if editor.tls != tls && editor.port.trim() == tn5250_port(tls).to_string() {
        editor.port = tn5250_port(editor.tls).to_string();
    }
    option_label(ui, &t!("host-tn5250-ccsid"), "ccsid");
    ComboBox::from_id_salt(("tn5250-ccsid", editor.id))
        .width(ui.available_width())
        .selected_text(ccsid_label(editor.ccsid))
        .show_ui(ui, |ui| {
            for ccsid in tn5250::codepage::CCSIDS {
                ui.selectable_value(&mut editor.ccsid, ccsid, ccsid_label(ccsid));
            }
        });
    ui.label(weak(t!("host-tn5250-ccsid-note")).size(11.0));
    ui.checkbox(&mut editor.wide, t!("host-tn5250-wide")).on_hover_text(t!("host-tn5250-wide-hint"));
    option_field(ui, &t!("host-tn5250-device"), "device", &mut editor.device, &t!("host-tn5250-device-hint"));
    ui.add_space(4.0);
    let id = editor.id;
    let count = usize::from(editor.advanced.color != ColorChoice::None) + usize::from(editor.advanced.theme.is_some());
    CollapsingHeader::new(t!("host-look", count = count))
        .id_salt(("tn5250-look", id))
        .default_open(count > 0)
        .show(ui, |ui| look_ui(ui, &mut editor.advanced, id, theme_names));
}

/// Warning color and theme: Terminaal's own options.
fn look_ui(ui: &mut Ui, a: &mut Advanced, id: u64, theme_names: &[String]) {
    ui.label(weak(t!("adv-color"))).on_hover_text(t!("adv-color-hint"));
    ui.horizontal(|ui| {
        if let Some([r, g, b]) = a.color.rgb() {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
            ui.painter().rect_filled(rect, CornerRadius::same(3), egui::Color32::from_rgb(r, g, b));
        }
        ComboBox::from_id_salt(("ssh-color", id)).width(ui.available_width().min(160.0)).selected_text(a.color.label()).show_ui(
            ui,
            |ui| {
                ui.selectable_value(&mut a.color, ColorChoice::None, t!("adv-color-none"));
                for i in 0..HOST_COLORS.len() {
                    ui.selectable_value(&mut a.color, ColorChoice::Named(i), color_name(i));
                }
                let custom = match a.color {
                    ColorChoice::Custom(rgb) => rgb,
                    other => other.rgb().unwrap_or([0x80; 3]),
                };
                ui.selectable_value(&mut a.color, ColorChoice::Custom(custom), t!("adv-color-custom"));
            },
        );
        if let ColorChoice::Custom(rgb) = &mut a.color {
            ui.color_edit_button_srgb(rgb);
        }
    });

    ui.label(weak(t!("adv-theme"))).on_hover_text(t!("adv-theme-hint"));
    let window = t!("adv-theme-window");
    let selected = a.theme.clone().unwrap_or_else(|| window.clone());
    ComboBox::from_id_salt(("ssh-theme", id)).width(ui.available_width()).selected_text(selected).show_ui(ui, |ui| {
        ui.selectable_value(&mut a.theme, None, window);
        // A theme that's gone stays pickable, so opening the form keeps it.
        if let Some(name) = a.theme.clone().filter(|name| !theme_names.iter().any(|n| n.eq_ignore_ascii_case(name))) {
            ui.selectable_value(&mut a.theme, Some(name.clone()), name);
        }
        for name in theme_names {
            ui.selectable_value(&mut a.theme, Some(name.clone()), name);
        }
    });
    ui.label(weak(t!("adv-look-note")).size(11.0));
}

fn group(ui: &mut Ui, title: &str) {
    ui.add_space(6.0);
    ui.label(RichText::new(title).strong().size(12.0));
}

/// A label with the matching ssh_config keyword next to it.
fn option_label(ui: &mut Ui, label: &str, keyword: &str) {
    ui.horizontal_wrapped(|ui| {
        ui.label(weak(label));
        ui.label(RichText::new(keyword).monospace().size(10.0).color(theme::colors().text_weak));
    });
}

fn option_field(ui: &mut Ui, label: &str, keyword: &str, value: &mut String, hint: &str) -> egui::Response {
    option_label(ui, label, keyword);
    ui.add(TextEdit::singleline(value).desired_width(f32::INFINITY).hint_text(hint))
}

fn text_field(ui: &mut Ui, label: &str, value: &mut String, hint: &str) -> egui::Response {
    ui.label(weak(label));
    ui.add(TextEdit::singleline(value).desired_width(f32::INFINITY).hint_text(hint))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Saving is refused (`hosts_error` set), so nothing here can touch
    /// the real ~/.config/terminaal even by accident.
    fn data() -> SshData {
        let mut config_host = Host::new("cfg", "cfg.example");
        config_host.identities = vec!["~/.ssh/id_cfg".into()];
        config_host.identities_only = true;
        config_host.options.local_forward = vec!["8080 localhost:80".into()];
        config_host.options.compression = true;
        let mut saved = Host::new("a", "a.example");
        saved.key = Some("work".into());
        saved.logins = vec![Login { user: "root".into(), key: None }];
        let mut ibm_i = Host::new("PUB400", "pub400.com");
        ibm_i.protocol = Protocol::Tn5250;
        ibm_i.port = 992;
        ibm_i.tls = true;
        ibm_i.ccsid = Some(273);
        let key = keys::Key { name: "work".into(), file: Some("/nonexistent/key".into()), agent_key: None, generated: false };
        SshData {
            catalog: Catalog { saved: vec![saved, ibm_i], config: vec![config_host], keys: vec![key] },
            hosts_error: Some("test".into()),
            keys_error: None,
            hosts_generation: 0,
        }
    }

    #[test]
    fn renders_every_state_headless() {
        let ctx = egui::Context::default();
        let mut data = data();
        let mut panel = SshPanel::new(&data);
        let mut actions = Vec::new();
        let states: [(Option<Selection>, Option<HostEditor>); 7] = [
            (Some(Selection::Saved(0)), None),
            (Some(Selection::Saved(1)), None),
            (None, Some(HostEditor::from_host(&data.catalog.saved[1].clone(), Some(1)))),
            (Some(Selection::Config(0)), None),
            (None, Some(HostEditor::new())),
            // Forwards and options set: both fold-outs open and lay out.
            (None, Some(HostEditor::from_host(&data.catalog.config[0].clone(), None))),
            (None, Some(HostEditor::from_host(&data.catalog.saved[0].clone(), Some(0)))),
        ];
        for (selected, editor) in states {
            panel.selected = selected;
            panel.editor = editor;
            for _ in 0..2 {
                ctx.run_ui(egui::RawInput::default(), |ui| panel.show(ui, &mut data, None, &mut actions))
                    .drop_without_applying_deltas();
            }
        }
        // The active tab's forwards in every state.
        use crate::ssh::forward::ForwardStatus;
        let status = |state, remote| ForwardStatus { label: "localhost:8080 → db:5432".into(), remote, state };
        let tab = TabForwards {
            label: "me@host".into(),
            forwards: vec![
                status(ForwardState::Active, false),
                status(ForwardState::Starting, true),
                status(ForwardState::Paused, true),
                status(ForwardState::Failed("Address already in use".into()), false),
            ],
        };
        ctx.run_ui(egui::RawInput::default(), |ui| panel.show(ui, &mut data, Some(&tab), &mut actions))
            .drop_without_applying_deltas();
        assert!(actions.is_empty());
    }

    #[test]
    fn form_round_trips_every_field() {
        let data = data();
        let mut host = Host::new("full", "full.example");
        host.port = 2222;
        host.user = "me".into();
        host.key = Some("work".into());
        host.logins = vec![Login { user: "root".into(), key: None }];
        host.identities = vec!["~/.ssh/a".into(), "~/.ssh/b".into()];
        host.identities_only = true;
        host.identity_agent = Some("none".into());
        host.proxy_jump = Some("a".into());
        host.options = Options {
            connect_timeout: Some(5),
            server_alive_interval: Some(0),
            server_alive_count_max: Some(2),
            compression: true,
            address_family: AddressFamily::Inet,
            preferred_authentications: Some("publickey".into()),
            forward_agent: Some("$OTHER_AGENT".into()),
            strict_host_key_checking: HostKeyCheck::Yes,
            user_known_hosts_file: Some("~/.ssh/kh".into()),
            remote_command: Some("tmux attach".into()),
            set_env: vec!["A=1".into(), "B=x y".into()],
            send_env: vec!["LANG".into(), "LC_*".into()],
            local_forward: vec!["127.0.0.1:8080 localhost:80".into(), "~/db.sock /run/pg.sock".into()],
            remote_forward: vec!["9000 [::1]:9000".into(), "*:1080".into(), "9001 ~/app.sock".into()],
            dynamic_forward: vec!["[::1]:1080".into()],
            kex_algorithms: Some("-diffie-hellman-group1-sha1".into()),
            host_key_algorithms: Some("^ssh-ed25519".into()),
            ciphers: Some("aes256-ctr".into()),
            macs: Some("hmac-sha2-256".into()),
            system: Some("debian".into()),
            color: Some("orange".into()),
            theme: Some("Nord".into()),
            ..Options::default()
        };
        // Absolute on the system the test runs on.
        let absolute = if cfg!(windows) { r"C:\data\notes" } else { "/data/notes" };
        host.syncs = vec![
            SyncPair { local: "~/site".into(), remote: "/srv/www".into(), direction: SyncDirection::Upload, delete_remote: true, live: true, exclude: vec![".git".into(), "*.tmp".into()], ..SyncPair::default() },
            SyncPair { local: absolute.into(), remote: "notes".into(), delete_local: true, delete_remote: true, ..SyncPair::default() },
        ];
        assert_eq!(HostEditor::from_host(&host, None).to_host(&data).unwrap(), host);
        let cfg = data.catalog.config[0].clone();
        assert_eq!(HostEditor::from_host(&cfg, None).to_host(&data).unwrap(), cfg);
        host.options.color = Some("#1a2b3c".into());
        assert_eq!(HostEditor::from_host(&host, None).to_host(&data).unwrap(), host);

        let mut ibm_i = Host::new("ibm", "ibm.example");
        ibm_i.protocol = Protocol::Tn5250;
        ibm_i.port = 992;
        ibm_i.tls = true;
        ibm_i.ccsid = Some(1141);
        ibm_i.wide = true;
        ibm_i.device = Some("TERMINAAL1".into());
        ibm_i.options.color = Some("green".into());
        ibm_i.options.theme = Some("Nord".into());
        assert_eq!(HostEditor::from_host(&ibm_i, None).to_host(&data).unwrap(), ibm_i);
        // The default code page isn't written.
        ibm_i.ccsid = Some(37);
        assert_eq!(HostEditor::from_host(&ibm_i, None).to_host(&data).unwrap().ccsid, None);
    }

    #[test]
    fn switching_to_5250_drops_the_ssh_settings_and_moves_the_port() {
        let data = data();
        let mut editor = HostEditor::from_host(&data.catalog.saved[0].clone(), None);
        editor.name = "as400".into();
        editor.set_protocol(Protocol::Tn5250);
        assert_eq!(editor.port, "23");
        editor.tls = true;
        editor.port = "992".into();
        editor.device = "bad name".into();
        assert!(editor.to_host(&data).unwrap_err().contains("Gerätename"));
        editor.device = "qpadev01".into();
        let host = editor.to_host(&data).unwrap();
        assert_eq!((host.port, host.tls, host.device.as_deref()), (992, true, Some("QPADEV01")));
        // Logins and keys of the SSH form don't come along.
        assert!(host.key.is_none() && host.logins.is_empty() && host.user.is_empty());
        editor.set_protocol(Protocol::Ssh);
        assert_eq!(editor.port, "22");
    }

    /// A key the request can read: the agent's copy of a fresh one.
    fn agent_key(name: &str) -> keys::Key {
        use ssh_key::rand_core::OsRng;
        use ssh_key::{Algorithm, PrivateKey};
        let mut public = PrivateKey::random(&mut OsRng, Algorithm::Ed25519).unwrap().public_key().clone();
        public.set_comment("me@laptop");
        keys::Key { name: name.into(), file: None, agent_key: Some(public.to_openssh().unwrap()), generated: false }
    }

    #[test]
    fn installing_a_key_logs_in_with_that_key_alone_and_offers_to_keep_it() {
        let mut data = data();
        data.catalog.keys.push(agent_key("laptop"));
        let host = data.catalog.saved[0].clone();
        let mut panel = SshPanel::new(&data);
        panel.toggle_install(&data, &host, Selection::Saved(0));
        let view = panel.install.as_mut().unwrap();
        assert_eq!(view.key.as_deref(), Some("work"), "the login's own key first");
        // Its file can't be read: no tab.
        assert!(view.request(&data, &host).is_err());

        // The second login (root) has none: the key picked stays.
        view.key = Some("laptop".into());
        view.login = 1;
        view.pick_key(&data, &host);
        assert_eq!(view.key.as_deref(), Some("laptop"));
        let request = view.request(&data, &host).unwrap();
        assert_eq!(request.target.user, "root");
        let auth = &request.target.auth;
        assert!(auth.restrict && auth.files.is_empty(), "only that key, then the password");
        assert_eq!(auth.agent_keys, vec![data.catalog.keys[1].public_blob().unwrap()]);
        assert_eq!(request.key.name, "laptop");
        assert!(request.key.line.starts_with("ssh-ed25519 ") && request.key.line.ends_with(" me@laptop"));
        assert_eq!(request.use_key, Some(LoginRef { host: "a".into(), index: 1, user: "root".into() }));
        view.use_key = false;
        assert_eq!(view.request(&data, &host).unwrap().use_key, None);

        // From ~/.ssh/config: the key goes there, the host stays as it is.
        let config = data.catalog.config[0].clone();
        panel.toggle_install(&data, &config, Selection::Config(0));
        let view = panel.install.as_mut().unwrap();
        assert!(view.selection == Selection::Config(0));
        view.key = Some("laptop".into());
        let request = view.request(&data, &config).unwrap();
        assert_eq!(request.use_key, None);
        assert!(request.target.auth.files.is_empty(), "not its IdentityFile");

        // One view at a time; another host closes it.
        panel.toggle_host_keys(&data, &config, Selection::Config(0));
        assert!(panel.install.is_none() && panel.host_keys.is_some());
        panel.toggle_install(&data, &config, Selection::Config(0));
        assert!(panel.install.is_some() && panel.host_keys.is_none());
        panel.toggle_install(&data, &config, Selection::Config(0));
        assert!(panel.install.is_none());
    }

    #[test]
    fn the_install_view_draws_with_and_without_keys() {
        let ctx = egui::Context::default();
        let mut data = data();
        data.catalog.saved[0].logins.push(Login { user: "deploy".into(), key: None });
        let mut panel = SshPanel::new(&data);
        let mut actions = Vec::new();
        for selection in [Selection::Saved(0), Selection::Config(0)] {
            for keys in [data.catalog.keys.clone(), Vec::new()] {
                data.catalog.keys = keys;
                let host = match selection {
                    Selection::Saved(i) => data.catalog.saved[i].clone(),
                    Selection::Config(i) => data.catalog.config[i].clone(),
                };
                panel.selected = Some(selection);
                panel.install = Some(InstallView::new(&data, &host, selection));
                for _ in 0..2 {
                    ctx.run_ui(egui::RawInput::default(), |ui| panel.show(ui, &mut data, None, &mut actions))
                        .drop_without_applying_deltas();
                }
                assert!(panel.install.is_some());
            }
            data = self::data();
        }
        assert!(actions.is_empty());
    }

    #[test]
    fn a_key_on_the_server_is_kept_for_its_login_only_while_that_login_is_there() {
        let mut data = data();
        assert_eq!(key_installed(&mut data, "work", "me@a.example", None), Ok(t!("install-key-done", key = "work", target = "me@a.example")));
        for gone in [
            LoginRef { host: "a".into(), index: 1, user: "admin".into() },
            LoginRef { host: "a".into(), index: 5, user: "root".into() },
            LoginRef { host: "renamed".into(), index: 1, user: "root".into() },
        ] {
            let err = key_installed(&mut data, "work", "x", Some(&gone)).unwrap_err();
            assert!(err.contains("inzwischen"), "{err}");
        }
        // Saving is refused here: the login stays as it was.
        let login = LoginRef { host: "a".into(), index: 1, user: "root".into() };
        let err = key_installed(&mut data, "work", "x", Some(&login)).unwrap_err();
        assert!(err.contains("hosts.toml"), "{err}");
        assert_eq!(data.catalog.saved[0].logins[0].key, None);
    }

    #[test]
    fn connecting_to_an_ibm_i_host_opens_a_5250_tab() {
        let data = data();
        let mut panel = SshPanel::new(&data);
        let mut actions = Vec::new();
        panel.connect(&data, &data.catalog.saved[1].clone(), 0, &mut actions);
        match actions.as_slice() {
            [SidebarAction::Connect5250(target)] => assert_eq!((target.port, target.ccsid), (992, 273)),
            _ => panic!("expected a 5250 connection"),
        }
    }

    #[test]
    fn commit_rejects_bad_hosts_before_saving() {
        let mut data = data();
        let mut panel = SshPanel::new(&data);
        let mut try_commit = |edit: &dyn Fn(&mut HostEditor)| {
            let mut editor = HostEditor::new();
            editor.host = "b.example".into();
            edit(&mut editor);
            panel.editor = Some(editor);
            panel.commit(&mut data)
        };
        let forward = |listen: &str, target: &str| ForwardRow { kind: RowKind::Local, listen: listen.into(), target: target.into() };

        assert!(try_commit(&|e| e.jump = "b.example".into()).unwrap_err().contains("sich selbst"));
        assert!(try_commit(&|e| e.port = "0".into()).unwrap_err().contains("Port"));
        assert!(try_commit(&|e| e.logins[0].key = Some("fehlt".into())).unwrap_err().contains("fehlt"));
        // An unknown key on a further login is caught too.
        assert!(try_commit(&|e| e.logins.push(Login { user: "x".into(), key: Some("weg".into()) })).unwrap_err().contains("weg"));
        assert!(try_commit(&|e| e.logins.push(Login::default())).unwrap_err().contains("doppelt"));
        assert!(try_commit(&|e| e.logins.push(Login { user: "a b".into(), key: None })).unwrap_err().contains("Leerzeichen"));
        assert!(try_commit(&|e| e.forwards.push(forward("8080", ""))).unwrap_err().contains("Ziel"));
        assert!(try_commit(&|e| e.forwards.push(forward("x", "h:1"))).unwrap_err().contains("Weiterleitung 1"));
        let sync = |local: &str, remote: &str| SyncRow { local: local.into(), remote: remote.into(), ..SyncRow::default() };
        assert!(try_commit(&|e| e.syncs.push(sync("relative/dir", "site"))).unwrap_err().contains("Ordnerpaar 1"));
        assert!(try_commit(&|e| e.syncs.push(sync("~/site", ""))).unwrap_err().contains("Beide Ordner"));
        assert!(try_commit(&|e| e.advanced.connect_timeout = "zehn".into()).unwrap_err().contains("Zahl"));
        assert!(try_commit(&|e| e.advanced.set_env = "X Y".into()).unwrap_err().contains("SetEnv"));
        assert!(
            try_commit(&|e| {
                e.jump = "a".into();
                e.advanced.proxy_command = "nc %h %p".into();
            })
            .unwrap_err()
            .contains("ProxyCommand")
        );
        // A blank forward row is ignored; the rest is valid, so only the
        // (refused) save fails.
        assert!(try_commit(&|e| e.forwards.push(ForwardRow::default())).unwrap_err().contains("unlesbar"));
        // Adopting the ~/.ssh/config host keeps its IdentityFile/IdentitiesOnly
        // -- valid, so it only fails at the (refused) save.
        let cfg = data.catalog.config[0].clone();
        panel.editor = Some(HostEditor::from_host(&cfg, None));
        assert!(panel.commit(&mut data).unwrap_err().contains("unlesbar"));
        assert_eq!(data.catalog.saved.len(), 2, "nothing was added");
    }

    /// The known_hosts view against a throwaway `UserKnownHostsFile`,
    /// never ~/.ssh: shown, asked, removed.
    #[test]
    fn host_key_view_shows_and_removes_entries() {
        const KEY: &str = "AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl";
        let dir = std::env::temp_dir().join(format!("terminaal-ssh-panel-kh-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("known_hosts");
        std::fs::write(&file, format!("# kept\na.example ssh-ed25519 {KEY}\nb.example ssh-ed25519 {KEY}\n")).unwrap();

        let mut data = data();
        data.catalog.saved[0].options.user_known_hosts_file = Some(file.display().to_string());
        let mut panel = SshPanel::new(&data);
        let host = data.catalog.saved[0].clone();
        panel.toggle_host_keys(&data, &host, Selection::Saved(0));
        let view = panel.host_keys.as_ref().unwrap();
        assert_eq!(view.entry, "a.example");
        assert_eq!(view.entries.as_ref().unwrap().len(), 1);

        let ctx = egui::Context::default();
        let mut actions = Vec::new();
        for confirm in [false, true] {
            panel.host_keys.as_mut().unwrap().confirm = confirm;
            ctx.run_ui(egui::RawInput::default(), |ui| panel.show(ui, &mut data, None, &mut actions)).drop_without_applying_deltas();
        }

        let result = panel.host_keys.as_mut().unwrap().remove();
        assert!(result.unwrap().contains("a.example"));
        assert!(panel.host_keys.as_ref().unwrap().entries.as_ref().unwrap().is_empty());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), format!("# kept\nb.example ssh-ed25519 {KEY}\n"));
        ctx.run_ui(egui::RawInput::default(), |ui| panel.show(ui, &mut data, None, &mut actions)).drop_without_applying_deltas();

        // A second click on the button hides the view again.
        panel.toggle_host_keys(&data, &host, Selection::Saved(0));
        assert!(panel.host_keys.is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn badges_show_the_key_and_further_logins() {
        let mut host = Host::new("h", "h.example");
        assert_eq!(badge(&host), None);
        host.logins = vec![Login::default(), Login::default()];
        assert_eq!(badge(&host).as_deref(), Some("+2 Logins"));
        host.key = Some("work".into());
        assert_eq!(badge(&host).as_deref(), Some("work +2"));
    }
}
