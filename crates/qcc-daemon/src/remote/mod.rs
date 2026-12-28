//! Remote access: an HTTP gateway that serves the browser app and a WebSocket to the
//! daemon's API, for a phone in the same network. Off until the user turns it on.
//!
//! The state lives here and is driven by the core (`remote.*` methods); the gateway's
//! tasks read the devices' token hashes from a [`KeyRing`] they share with it.

mod auth;
mod gateway;
mod links;
pub(crate) mod values;

use std::net::{IpAddr, SocketAddr, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use qcc_protocol::jsonrpc::{RpcError, codes};
use qcc_protocol::methods::{
    RemoteDevice, RemoteEnableParams, RemotePairParams, RemotePairResult, RemoteRevokeParams,
    RemoteStatusResult,
};
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::watch;

use crate::core::Command;
use crate::user_file::UserFile;
pub(crate) use links::{Link, Links};

pub(crate) const DEFAULT_PORT: u16 = 7470;
/// A gateway that could not start with the daemon (no network yet) tries again this often.
const RETRY_EVERY: Duration = Duration::from_secs(30);

#[derive(Debug, Default, Serialize, Deserialize)]
struct Stored {
    #[serde(default)]
    enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    listen: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    hosts: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    trusted_proxies: Vec<IpAddr>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    public_url: Option<String>,
    #[serde(default)]
    devices: Vec<StoredDevice>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredDevice {
    #[serde(flatten)]
    device: RemoteDevice,
    token_sha256: String,
}

/// The token hashes of the paired devices, as the gateway's connections see them.
/// A connection looks again whenever `changed` ticks and closes if its device is gone.
pub(crate) struct KeyRing {
    devices: RwLock<Vec<(String, String)>>,
    changed: watch::Sender<u64>,
}

impl KeyRing {
    fn new(devices: &[StoredDevice]) -> Self {
        let ring = Self { devices: RwLock::default(), changed: watch::Sender::new(0) };
        ring.set(devices);
        ring
    }

    fn set(&self, devices: &[StoredDevice]) {
        *self.devices.write().expect("the key ring is never poisoned") = devices
            .iter()
            .map(|stored| (stored.device.id.clone(), stored.token_sha256.clone()))
            .collect();
        self.changed.send_modify(|generation| *generation += 1);
    }

    fn find(&self, token: &str) -> Option<String> {
        let devices = self.devices.read().expect("the key ring is never poisoned");
        auth::find_device(token, devices.iter().map(|(id, hash)| (id.as_str(), hash.as_str())))
    }

    fn contains(&self, device: &str) -> bool {
        let devices = self.devices.read().expect("the key ring is never poisoned");
        devices.iter().any(|(id, _)| id == device)
    }
}

struct Running {
    address: SocketAddr,
    url: String,
    gateway: Arc<gateway::Gateway>,
    /// Owns the listener. None once [`Running::shut_down`] took it.
    task: Option<tokio::task::JoinHandle<()>>,
    /// Tells the gateway's open connections to close.
    stop: watch::Sender<bool>,
}

impl Running {
    /// Stops the gateway. The listener is closed only when the aborted task is dropped,
    /// which the runtime does later: whoever wants the address again awaits the handle.
    fn shut_down(mut self) -> Option<tokio::task::JoinHandle<()>> {
        let task = self.task.take();
        if let Some(task) = &task {
            task.abort();
        }
        task
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        if let Some(task) = &self.task {
            task.abort();
        }
        let _ = self.stop.send(true);
    }
}

/// Answers a `remote.enable`, at once or after the old listener let its address go.
pub(crate) type EnableReply = Box<dyn FnOnce(Result<RemoteStatusResult, RpcError>) + Send>;

/// The settings a `remote.enable` asks for, checked.
struct Wanted {
    listen: Option<String>,
    address: SocketAddr,
    hosts: Vec<String>,
    trusted_proxies: Vec<IpAddr>,
    public_url: Option<PublicUrl>,
}

impl Wanted {
    fn access(&self) -> gateway::Access {
        access(&self.hosts, &self.trusted_proxies, self.public_url.as_ref())
    }
}

/// A move to an address the old listener was in the way of, waiting for it to go.
pub(crate) struct Rebind {
    generation: u64,
    wanted: Wanted,
    old_address: SocketAddr,
    reply: EnableReply,
    attempts_left: u32,
}

impl Rebind {
    fn send(self, commands: &UnboundedSender<Command>) {
        let rebound = move |core: &mut crate::core::Core| core.remote_rebound(self);
        let _ = commands.send(Command::Continue(Box::new(rebound)));
    }
}

const REBIND_ATTEMPTS: u32 = 20;
const REBIND_PAUSE: Duration = Duration::from_millis(50);

/// Why the gateway did not listen.
struct ListenError {
    message: String,
    /// Another socket holds the address: maybe the gateway's own previous one.
    in_use: bool,
}

impl From<String> for ListenError {
    fn from(message: String) -> Self {
        Self { message, in_use: false }
    }
}

pub(crate) struct Remote {
    file: UserFile<Stored>,
    stored: Stored,
    keys: Arc<KeyRing>,
    links: Arc<Links>,
    web_dir: Option<PathBuf>,
    commands: UnboundedSender<Command>,
    running: Option<Running>,
    error: Option<String>,
    /// Counts starts and stops; a retry scheduled before the latest one is dropped.
    generation: u64,
}

impl Remote {
    pub(crate) fn open(
        file: PathBuf,
        web_dir: Option<PathBuf>,
        commands: UnboundedSender<Command>,
    ) -> Self {
        let (file, stored) = UserFile::open(file, |text| serde_json::from_str::<Stored>(text));
        let keys = Arc::new(KeyRing::new(&stored.devices));
        let web_dir = web_dir.or_else(find_web_dir);
        let links = Arc::default();
        Self {
            file,
            stored,
            keys,
            links,
            web_dir,
            commands,
            running: None,
            error: None,
            generation: 0,
        }
    }

    /// At the daemon's start: listen if the user left the gateway on.
    pub(crate) fn resume(&mut self) {
        if self.stored.enabled {
            self.start_or_retry();
        }
    }

    pub(crate) fn status(&self) -> RemoteStatusResult {
        RemoteStatusResult {
            enabled: self.stored.enabled,
            listen: self.stored.listen.clone(),
            hosts: self.stored.hosts.clone(),
            trusted_proxies: self
                .stored
                .trusted_proxies
                .iter()
                .map(|address| address.to_string())
                .collect(),
            public_url: self.stored.public_url.clone(),
            address: self.running.as_ref().map(|running| running.address.to_string()),
            url: self.running.as_ref().map(|running| self.app_url(running)),
            error: self.error.clone(),
            web_dir: self
                .web_dir
                .as_ref()
                .filter(|dir| dir.join("index.html").is_file())
                .map(|dir| dir.display().to_string()),
            devices: self.stored.devices.iter().map(|stored| stored.device.clone()).collect(),
        }
    }

    /// Applies new settings without losing a working gateway: names and proxies change
    /// on the fly when the address stays; a new address is listened on before the old
    /// one is let go, or, when it is the same socket address, right after it, and the
    /// old one is taken back if the new one fails.
    pub(crate) fn enable(&mut self, params: RemoteEnableParams, reply: EnableReply) {
        let wanted = match self.wanted(params) {
            Ok(wanted) => wanted,
            Err(error) => return reply(Err(error)),
        };
        if let Some(running) = &self.running
            && same_socket(wanted.address, running.address)
        {
            running.gateway.set_access(wanted.access());
            return reply(self.enabled(wanted));
        }
        match self.listen(wanted.address, wanted.access()) {
            Ok(running) => {
                self.stop();
                self.running = Some(running);
                reply(self.enabled(wanted));
            }
            Err(error)
                if error.in_use
                    && self
                        .running
                        .as_ref()
                        .is_some_and(|running| overlaps(wanted.address, running.address)) =>
            {
                self.rebind(wanted, reply);
            }
            Err(error) => reply(Err(RpcError::new(codes::INTERNAL_ERROR, error.message))),
        }
    }

    /// The new address overlaps the one the gateway listens on: let that go, then
    /// listen once the runtime has really closed it.
    fn rebind(&mut self, wanted: Wanted, reply: EnableReply) {
        let old = self.running.take().expect("rebind is for a running gateway");
        let old_address = old.address;
        let task = old.shut_down();
        self.generation += 1;
        let rebind = Rebind {
            generation: self.generation,
            wanted,
            old_address,
            reply,
            attempts_left: REBIND_ATTEMPTS,
        };
        let commands = self.commands.clone();
        tokio::spawn(async move {
            if let Some(task) = task {
                let _ = task.await;
            }
            rebind.send(&commands);
        });
    }

    pub(crate) fn rebound(&mut self, mut rebind: Rebind) {
        if rebind.generation != self.generation {
            let message = "remote access was changed again meanwhile";
            return (rebind.reply)(Err(RpcError::new(codes::INTERNAL_ERROR, message)));
        }
        let error = match self.listen(rebind.wanted.address, rebind.wanted.access()) {
            Ok(running) => {
                self.error = None;
                self.running = Some(running);
                return (rebind.reply)(self.enabled(rebind.wanted));
            }
            // A process the daemon started may hold a copy of the old listener for the
            // moment between its fork and its exec.
            Err(error) if error.in_use && rebind.attempts_left > 0 => {
                rebind.attempts_left -= 1;
                let commands = self.commands.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(REBIND_PAUSE).await;
                    rebind.send(&commands);
                });
                return;
            }
            Err(error) => error.message,
        };
        // The settings stored are still the old ones: go back to them.
        let old_address = rebind.old_address;
        let message = match self.listen(old_address, self.access()) {
            Ok(running) => {
                self.running = Some(running);
                format!("{error}; still listening on {old_address}")
            }
            Err(back) => {
                self.start_or_retry();
                format!("{error}; and cannot listen on {old_address} again: {}", back.message)
            }
        };
        (rebind.reply)(Err(RpcError::new(codes::INTERNAL_ERROR, message)))
    }

    fn wanted(&self, params: RemoteEnableParams) -> Result<Wanted, RpcError> {
        let listen = params.listen.or_else(|| self.stored.listen.clone());
        if let Some(listen) = &listen {
            parse_listen(listen).map_err(invalid)?;
        }
        let hosts = params.hosts.unwrap_or_else(|| self.stored.hosts.clone());
        for host in &hosts {
            if host.is_empty() || host.contains([':', '/', '@', ' ']) {
                return Err(invalid(format!("{host:?} is not a host name")));
            }
        }
        let trusted_proxies = match params.trusted_proxies {
            None => self.stored.trusted_proxies.clone(),
            Some(proxies) => proxies
                .iter()
                .map(|proxy| {
                    proxy
                        .parse::<IpAddr>()
                        .map_err(|_| invalid(format!("{proxy:?} is not an IP address of a proxy")))
                })
                .collect::<Result<_, _>>()?,
        };
        let public_url = match params.public_url.as_deref().map(str::trim) {
            None => self.public_url(),
            Some("") => None,
            Some(url) => Some(PublicUrl::parse(url).map_err(invalid)?),
        };
        let address = listen_address(listen.as_deref())
            .map_err(|error| RpcError::new(codes::INTERNAL_ERROR, error))?;
        Ok(Wanted { listen, address, hosts, trusted_proxies, public_url })
    }

    /// The gateway listens with `wanted`: remember it.
    fn enabled(&mut self, wanted: Wanted) -> Result<RemoteStatusResult, RpcError> {
        self.stored.listen = wanted.listen;
        self.stored.hosts = wanted.hosts;
        self.stored.trusted_proxies = wanted.trusted_proxies;
        self.stored.public_url = wanted.public_url.map(|url| url.url);
        self.stored.enabled = true;
        self.error = None;
        self.save()?;
        Ok(self.status())
    }

    fn access(&self) -> gateway::Access {
        access(&self.stored.hosts, &self.stored.trusted_proxies, self.public_url().as_ref())
    }

    /// The stored public address. It was checked when it was set; one that no longer
    /// parses (a file edited by hand) is ignored rather than trusted.
    fn public_url(&self) -> Option<PublicUrl> {
        let stored = self.stored.public_url.as_deref()?;
        PublicUrl::parse(stored)
            .inspect_err(|error| tracing::warn!(%error, "ignoring the stored public address"))
            .ok()
    }

    /// Where a browser opens the app: the public address, else the gateway's own.
    fn app_url(&self, running: &Running) -> String {
        self.public_url().map_or_else(|| running.url.clone(), |url| url.url)
    }

    pub(crate) fn links(&self) -> Arc<Links> {
        Arc::clone(&self.links)
    }

    pub(crate) fn disable(&mut self) -> Result<RemoteStatusResult, RpcError> {
        self.stop();
        self.links.clear();
        self.stored.enabled = false;
        self.save()?;
        Ok(self.status())
    }

    pub(crate) fn pair(
        &mut self,
        params: RemotePairParams,
        now: u64,
    ) -> Result<RemotePairResult, RpcError> {
        let base = match params.url.as_deref().map(str::trim) {
            Some(url) => Some(PublicUrl::parse(url).map_err(invalid)?.url),
            None => self.running.as_ref().map(|running| self.app_url(running)),
        };
        let name = match params.name.map(|name| name.trim().to_owned()) {
            Some(name) if name.is_empty() => return Err(invalid("a device needs a name")),
            Some(name) => name,
            None => self.free_name(),
        };
        let token = auth::new_token();
        let device = RemoteDevice {
            id: self.free_id(),
            name,
            created_at: now,
            last_seen_at: None,
            last_address: None,
        };
        self.stored
            .devices
            .push(StoredDevice { device: device.clone(), token_sha256: auth::token_hash(&token) });
        self.keys.set(&self.stored.devices);
        self.save()?;
        tracing::info!(device = %device.id, name = %device.name, "a remote device was paired");
        let url = base.map(|base| format!("{base}#pair={token}"));
        Ok(RemotePairResult { device, token, url })
    }

    pub(crate) fn revoke(
        &mut self,
        params: RemoteRevokeParams,
    ) -> Result<RemoteStatusResult, RpcError> {
        let device = self.device(&params.device)?.clone();
        self.stored.devices.retain(|stored| stored.device.id != device.id);
        self.keys.set(&self.stored.devices);
        self.save()?;
        tracing::info!(device = %device.id, name = %device.name, "a remote device was revoked");
        Ok(self.status())
    }

    pub(crate) fn is_enabled(&self) -> bool {
        self.stored.enabled
    }

    pub(crate) fn is_paired(&self, device: &str) -> bool {
        self.stored.devices.iter().any(|stored| stored.device.id == device)
    }

    /// A paired device by its id, or by a name only one device has.
    pub(crate) fn device(&self, name: &str) -> Result<&RemoteDevice, RpcError> {
        let devices = || self.stored.devices.iter().map(|stored| &stored.device);
        if let Some(device) = devices().find(|device| device.id == name) {
            return Ok(device);
        }
        let mut named = devices().filter(|device| device.name == name);
        match (named.next(), named.next()) {
            (Some(device), None) => Ok(device),
            _ => Err(invalid(format!("no single device is called {name:?}"))),
        }
    }

    /// A device connected: kept for the list of devices, not for any decision.
    pub(crate) fn seen(&mut self, device: &str, address: IpAddr, now: u64) {
        let Some(stored) = self.stored.devices.iter_mut().find(|stored| stored.device.id == device)
        else {
            return;
        };
        stored.device.last_seen_at = Some(now);
        stored.device.last_address = Some(address.to_string());
        if let Err(error) = self.save() {
            tracing::warn!(%error, "cannot save when a remote device was seen");
        }
    }

    pub(crate) fn retry(&mut self, generation: u64) {
        if generation == self.generation && self.stored.enabled && self.running.is_none() {
            self.start_or_retry();
        }
    }

    fn start_or_retry(&mut self) {
        let Err(error) = self.start() else { return };
        tracing::warn!(%error, "the remote gateway did not start; trying again later");
        let generation = self.generation;
        let commands = self.commands.clone();
        tokio::spawn(async move {
            tokio::time::sleep(RETRY_EVERY).await;
            let retry = move |core: &mut crate::core::Core| core.remote_retry(generation);
            let _ = commands.send(Command::Continue(Box::new(retry)));
        });
    }

    fn start(&mut self) -> Result<(), String> {
        self.stop();
        let result = listen_address(self.stored.listen.as_deref())
            .map_err(ListenError::from)
            .and_then(|address| self.listen(address, self.access()))
            .map_err(|error| error.message);
        self.error = result.as_ref().err().cloned();
        let running = result?;
        tracing::info!(address = %running.address, "the remote gateway is listening");
        self.running = Some(running);
        Ok(())
    }

    fn listen(&self, wanted: SocketAddr, access: gateway::Access) -> Result<Running, ListenError> {
        let listener = std::net::TcpListener::bind(wanted)
            .and_then(|listener| {
                listener.set_nonblocking(true)?;
                tokio::net::TcpListener::from_std(listener)
            })
            .map_err(|error| ListenError {
                message: format!("cannot listen on {wanted}: {error}"),
                in_use: error.kind() == std::io::ErrorKind::AddrInUse,
            })?;
        let address = listener.local_addr().map_err(|error| error.to_string())?;
        let shown = if address.ip().is_unspecified() {
            SocketAddr::new(lan_address()?, address.port())
        } else {
            address
        };
        let (stop, stopped) = watch::channel(false);
        let gateway = Arc::new(gateway::Gateway {
            keys: self.keys.clone(),
            links: self.links(),
            port: address.port(),
            access: RwLock::new(access),
            web_dir: self.web_dir.clone(),
            commands: self.commands.clone(),
            limiter: Mutex::new(auth::Limiter::new(Duration::from_secs(300), 10, 50)),
            ping_every: gateway::PING_EVERY,
            stopped,
        });
        let task = tokio::spawn(gateway::serve(listener, gateway.clone()));
        let url = format!("http://{shown}/");
        Ok(Running { address, url, gateway, task: Some(task), stop })
    }

    fn stop(&mut self) {
        self.generation += 1;
        self.error = None;
        if self.running.take().is_some() {
            tracing::info!("the remote gateway stopped");
        }
    }

    fn save(&mut self) -> Result<(), RpcError> {
        self.file.save(&self.stored).map_err(|error| {
            RpcError::new(
                codes::INTERNAL_ERROR,
                format!("cannot write {}: {error}", self.file.path().display()),
            )
        })
    }

    fn free_id(&self) -> String {
        loop {
            let mut bytes = [0u8; 3];
            getrandom::fill(&mut bytes).expect("the system has a source of randomness");
            let id: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
            if !self.stored.devices.iter().any(|stored| stored.device.id == id) {
                return id;
            }
        }
    }

    fn free_name(&self) -> String {
        (1..)
            .map(|number| format!("Device {number}"))
            .find(|name| !self.stored.devices.iter().any(|stored| &stored.device.name == name))
            .expect("some number is free")
    }
}

/// The address clients open the app by, when it is not the gateway's own: a reverse
/// proxy's, say. Only a scheme and an authority, as the app lives at the root.
#[derive(Debug, Clone, PartialEq, Eq)]
struct PublicUrl {
    /// `scheme://host[:port]/`, the scheme and the host in lower case.
    url: String,
    /// The host as a request's `Host` names it, to be let in.
    host: String,
}

impl PublicUrl {
    fn parse(url: &str) -> Result<Self, String> {
        let wrong = |why: &str| {
            format!(
                "{url:?} is not a public address: {why}; give one like https://qcc.home.example"
            )
        };
        let (scheme, rest) =
            url.split_once("://").ok_or_else(|| wrong("no http:// or https://"))?;
        let scheme = scheme.to_ascii_lowercase();
        if scheme != "http" && scheme != "https" {
            return Err(wrong("only http and https are served"));
        }
        let authority = rest.strip_suffix('/').unwrap_or(rest);
        if authority.contains(['/', '?', '#']) {
            return Err(wrong("the app lives at the root, so no path, query or fragment"));
        }
        if authority.contains('@') {
            return Err(wrong("no user name or password"));
        }
        let (host, _port) = auth::split_host(authority).ok_or_else(|| wrong("no host"))?;
        if host.starts_with('[') && host[1..host.len() - 1].parse::<std::net::Ipv6Addr>().is_err() {
            return Err(wrong("not an IPv6 address in the brackets"));
        }
        if host.contains(|c: char| c.is_whitespace() || c.is_control()) {
            return Err(wrong("the host has spaces"));
        }
        let authority = authority.to_ascii_lowercase();
        Ok(Self { url: format!("{scheme}://{authority}/"), host: host.to_ascii_lowercase() })
    }
}

/// What the gateway lets in: the names listed, and the public address's host.
fn access(
    hosts: &[String],
    trusted_proxies: &[IpAddr],
    public_url: Option<&PublicUrl>,
) -> gateway::Access {
    let mut hosts = hosts.to_vec();
    if let Some(url) = public_url
        && !hosts.iter().any(|host| host.eq_ignore_ascii_case(&url.host))
    {
        hosts.push(url.host.clone());
    }
    gateway::Access { hosts, trusted_proxies: trusted_proxies.to_vec() }
}

fn invalid(message: impl Into<String>) -> RpcError {
    RpcError::new(codes::INVALID_PARAMS, message)
}

/// Where to listen: `listen` as given, else this computer's address in the local
/// network on the default port.
fn listen_address(listen: Option<&str>) -> Result<SocketAddr, String> {
    match listen {
        Some(listen) => parse_listen(listen),
        None => Ok(SocketAddr::new(lan_address()?, DEFAULT_PORT)),
    }
}

/// Whether listening on `wanted` is listening where the gateway already does; port 0
/// asks for any port, so the one it got will do.
fn same_socket(wanted: SocketAddr, running: SocketAddr) -> bool {
    wanted.ip() == running.ip() && (wanted.port() == 0 || wanted.port() == running.port())
}

/// Whether the two can be in each other's way: the same port, on the same address or
/// with one of them listening on every address.
fn overlaps(one: SocketAddr, other: SocketAddr) -> bool {
    one.port() == other.port()
        && (one.ip() == other.ip() || one.ip().is_unspecified() || other.ip().is_unspecified())
}

/// `ip:port`, or an IP alone for the default port.
fn parse_listen(listen: &str) -> Result<SocketAddr, String> {
    listen
        .parse::<SocketAddr>()
        .or_else(|_| listen.parse::<IpAddr>().map(|ip| SocketAddr::new(ip, DEFAULT_PORT)))
        .map_err(|_| format!("{listen:?} is not an address: give an IP and a port, like 192.168.1.10:{DEFAULT_PORT}"))
}

/// This computer's address in its local network: the one the system would send from
/// to the outside. Connecting a UDP socket sends nothing; it only picks the route.
fn lan_address() -> Result<IpAddr, String> {
    let route = || -> std::io::Result<IpAddr> {
        let socket = UdpSocket::bind("0.0.0.0:0")?;
        // TEST-NET-1: never answered, only routed.
        socket.connect("192.0.2.1:9")?;
        Ok(socket.local_addr()?.ip())
    };
    let address = route().map_err(|error| {
        format!("cannot find this computer's address in the local network ({error}); give one with --listen")
    })?;
    match address {
        IpAddr::V4(v4) if v4.is_private() || v4.is_link_local() => Ok(address),
        _ => Err(format!(
            "this computer's address {address} is not in a private network; give the address to listen on with --listen"
        )),
    }
}

/// The browser app installed beside the daemon: `<bin>/web` (`./dev app`, a copied
/// install) or `<prefix>/share/qcc/web` (a package).
fn find_web_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let bin = exe.parent()?;
    let candidates = [bin.join("web"), bin.join("../share/qcc/web")];
    candidates.into_iter().find(|dir| dir.join("index.html").is_file()).map(|dir| normalize(&dir))
}

fn normalize(dir: &Path) -> PathBuf {
    dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listen_takes_an_address_with_or_without_a_port() {
        assert_eq!(parse_listen("192.168.1.10:8000").unwrap().port(), 8000);
        assert_eq!(parse_listen("192.168.1.10").unwrap().port(), DEFAULT_PORT);
        assert_eq!(parse_listen("[::1]:9000").unwrap().port(), 9000);
        assert!(parse_listen("pc.lan:8000").is_err());
    }

    #[test]
    fn the_same_address_or_any_port_is_where_the_gateway_listens() {
        let running: SocketAddr = "192.168.1.183:7470".parse().unwrap();
        assert!(same_socket(running, running));
        assert!(same_socket("192.168.1.183:0".parse().unwrap(), running));
        assert!(!same_socket("192.168.1.183:7471".parse().unwrap(), running));
        assert!(!same_socket("0.0.0.0:7470".parse().unwrap(), running));
        assert!(overlaps("0.0.0.0:7470".parse().unwrap(), running));
        assert!(!overlaps("0.0.0.0:7471".parse().unwrap(), running));
        assert!(!overlaps("127.0.0.1:7470".parse().unwrap(), running));
    }

    #[test]
    fn a_public_address_is_a_scheme_and_a_host_at_the_root() {
        let url = PublicUrl::parse("https://QCC.home.example").unwrap();
        assert_eq!(url.url, "https://qcc.home.example/");
        assert_eq!(url.host, "qcc.home.example");
        let url = PublicUrl::parse("http://192.168.1.20:8080/").unwrap();
        assert_eq!(url.url, "http://192.168.1.20:8080/");
        assert_eq!(url.host, "192.168.1.20");
        assert_eq!(PublicUrl::parse("https://[::1]:8443").unwrap().host, "[::1]");
        for wrong in [
            "qcc.home.example",
            "ftp://qcc.home.example",
            "https://",
            "https://qcc.home.example/qcc",
            "https://qcc.home.example/?a=1",
            "https://qcc.home.example/#pair",
            "https://user@qcc.home.example",
            "https://qcc.home.example:99999",
            "https://[nope]/",
        ] {
            assert!(PublicUrl::parse(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn the_public_host_is_let_in_once() {
        let url = PublicUrl::parse("https://qcc.home.example").unwrap();
        let listed = ["pc.lan".to_owned()];
        assert_eq!(access(&listed, &[], Some(&url)).hosts, ["pc.lan", "qcc.home.example"]);
        let listed = ["QCC.home.example".to_owned()];
        assert_eq!(access(&listed, &[], Some(&url)).hosts, ["QCC.home.example"]);
        assert!(access(&[], &[], None).hosts.is_empty());
    }
}
