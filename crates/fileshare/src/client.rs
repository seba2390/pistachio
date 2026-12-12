//! The app's side: one iroh endpoint with this Pistachio's key, and blocking calls to servers
//! by their key (the app calls from its background threads). Connections are kept and reused;
//! one that broke is made again once.

use std::collections::HashMap;
use std::io;
use std::path::Path;
use std::str::FromStr as _;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use iroh::endpoint::{Connection, presets};
use iroh::{Endpoint, EndpointAddr, EndpointId, SecretKey};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::runtime::Runtime;

use crate::protocol::{Entry, Request, Response, read_frame, write_frame};
use crate::{ALPN, random_hex};

/// How long reaching a server may take.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
/// How long an answer without a file may take.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(60);

pub struct Client {
    runtime: Runtime,
    endpoint: Endpoint,
    connections: Mutex<HashMap<EndpointId, Connection>>,
    /// Where servers are, when known without lookup (tests, the same network).
    addrs: Mutex<HashMap<EndpointId, EndpointAddr>>,
}

/// A server's key, the one a `host` names.
pub type Host = str;

impl Client {
    /// The client with secret key `key`, reaching servers through n0's relays and lookup.
    pub fn start(key: [u8; 32]) -> anyhow::Result<Self> {
        let runtime = runtime()?;
        let endpoint = runtime.block_on(
            Endpoint::builder(presets::N0)
                .secret_key(SecretKey::from_bytes(&key))
                .bind(),
        )?;
        Ok(Self::with(runtime, endpoint))
    }

    /// A client for tests: no relays or lookup, only addresses it is told
    /// ([`Self::remember`]).
    pub fn start_local(key: [u8; 32]) -> anyhow::Result<Self> {
        let runtime = runtime()?;
        let endpoint = runtime.block_on(local_endpoint(SecretKey::from_bytes(&key), Vec::new()))?;
        Ok(Self::with(runtime, endpoint))
    }

    fn with(runtime: Runtime, endpoint: Endpoint) -> Self {
        Self {
            runtime,
            endpoint,
            connections: Mutex::new(HashMap::new()),
            addrs: Mutex::new(HashMap::new()),
        }
    }

    /// This Pistachio's key (hex): who it is to servers.
    pub fn key(&self) -> String {
        self.endpoint.id().to_string()
    }

    /// Where a server is, so it is reached without lookup.
    pub fn remember(&self, addr: EndpointAddr) {
        self.addrs
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(addr.id, addr);
    }

    fn connection(&self, host: &Host) -> anyhow::Result<Connection> {
        let id = EndpointId::from_str(host).map_err(|_| anyhow::anyhow!("not a server's key"))?;
        if let Some(connection) = self
            .connections
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&id)
            .filter(|connection| connection.close_reason().is_none())
            .cloned()
        {
            return Ok(connection);
        }
        let addr = self
            .addrs
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&id)
            .cloned()
            .unwrap_or_else(|| EndpointAddr::new(id));
        let connection = self.runtime.block_on(async {
            tokio::time::timeout(CONNECT_TIMEOUT, self.endpoint.connect(addr, ALPN))
                .await
                .map_err(|_| unreachable())?
                .map_err(|error| anyhow::Error::new(Unreachable).context(error.to_string()))
        })?;
        self.connections
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(id, connection.clone());
        Ok(connection)
    }

    fn forget(&self, host: &Host) {
        if let Ok(id) = EndpointId::from_str(host) {
            self.connections
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .remove(&id);
        }
    }

    /// Does `once` on a connection to `host`, again on a new one if the connection broke.
    fn with_connection<T>(
        &self,
        host: &Host,
        once: impl Fn(Connection) -> anyhow::Result<T>,
    ) -> anyhow::Result<T> {
        let connection = self.connection(host)?;
        match once(connection) {
            Err(error) if !is_answer(&error) => {
                log::info!(
                    "the connection to {} broke, again: {error:#}",
                    &host[..8.min(host.len())]
                );
                self.forget(host);
                once(self.connection(host)?)
            }
            result => result,
        }
    }

    /// Asks `host` `request`; the server's refusals are [`crate::ServerError`]s.
    pub fn call(&self, host: &Host, request: &Request) -> anyhow::Result<Response> {
        self.with_connection(host, |connection| {
            self.runtime.block_on(async {
                tokio::time::timeout(ANSWER_TIMEOUT, async {
                    let (mut send, mut recv) = connection.open_bi().await?;
                    write_frame(&mut send, request).await?;
                    send.finish()?;
                    let response: Response = read_frame(&mut recv).await?;
                    answer(response)
                })
                .await
                .map_err(|_| unreachable())?
            })
        })
    }

    /// Sends the file at `file` to `host` as `path` of `project`.
    pub fn put(
        &self,
        host: &Host,
        project: &str,
        path: &str,
        file: &Path,
    ) -> anyhow::Result<Entry> {
        self.with_connection(host, |connection| {
            self.runtime.block_on(async {
                let mut source = tokio::fs::File::open(file).await?;
                let size = source.metadata().await?.len();
                let (mut send, mut recv) = connection.open_bi().await?;
                let request = Request::Put {
                    project: project.to_owned(),
                    path: path.to_owned(),
                    size,
                };
                write_frame(&mut send, &request).await?;
                let sent = tokio::io::copy(&mut (&mut source).take(size), &mut send).await;
                // A server that refuses the file (too large, not allowed) says why and stops
                // reading: its answer is what went wrong, not the sending.
                let sent = match sent {
                    Ok(sent) => sent,
                    Err(error) => {
                        return match read_frame::<_, Response>(&mut recv).await {
                            Ok(response) => {
                                answer(response).and_then(|other| Err(unexpected(&other)))
                            }
                            Err(_) => Err(error.into()),
                        };
                    }
                };
                anyhow::ensure!(sent == size, "the file changed while it was sent");
                send.finish()?;
                match answer(read_frame(&mut recv).await?)? {
                    Response::Entry(entry) => Ok(entry),
                    other => Err(unexpected(&other)),
                }
            })
        })
    }

    /// Gets `path` of `project` from `host` into `dest` (never half-written: a file beside it
    /// first, moved over it once whole).
    pub fn get(&self, host: &Host, project: &str, path: &str, dest: &Path) -> anyhow::Result<()> {
        let parent = dest.parent().unwrap_or_else(|| Path::new("."));
        std::fs::create_dir_all(parent)?;
        let temp = parent.join(format!(".download-{}", random_hex(6)));
        let got = self.with_connection(host, |connection| {
            self.runtime.block_on(async {
                let (mut send, mut recv) = connection.open_bi().await?;
                let request = Request::Get {
                    project: project.to_owned(),
                    path: path.to_owned(),
                };
                write_frame(&mut send, &request).await?;
                send.finish()?;
                let Response::File { size } = answer(read_frame(&mut recv).await?)? else {
                    anyhow::bail!("the server didn't send the file");
                };
                let mut out = tokio::fs::File::create(&temp).await?;
                let copied = tokio::io::copy(&mut (&mut recv).take(size), &mut out).await?;
                anyhow::ensure!(copied == size, "the file came incomplete");
                out.flush().await?;
                out.sync_all().await?;
                Ok(())
            })
        });
        match got {
            Ok(()) => std::fs::rename(&temp, dest).map_err(Into::into),
            Err(error) => {
                let _ = std::fs::remove_file(&temp);
                Err(error)
            }
        }
    }

    /// Closes the connections.
    pub fn close(&self) {
        self.runtime.block_on(self.endpoint.close());
    }

    /// The runtime, for a server in the same process (tests, "This device").
    pub fn runtime(&self) -> &Runtime {
        &self.runtime
    }
}

fn runtime() -> io::Result<Runtime> {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("fileshare")
        .enable_all()
        .build()
}

/// An endpoint without relays or lookup, on the loopback address.
pub async fn local_endpoint(key: SecretKey, alpns: Vec<Vec<u8>>) -> anyhow::Result<Endpoint> {
    Ok(Endpoint::builder(presets::Minimal)
        .relay_mode(iroh::RelayMode::Disabled)
        .clear_address_lookup()
        .secret_key(key)
        .alpns(alpns)
        // Without the default sockets: the IPv6 one listens on every network interface.
        .clear_ip_transports()
        .bind_addr("127.0.0.1:0")?
        .bind()
        .await?)
}

/// A server on the loopback address with a key of its own, for tests (here and in the app).
pub struct LocalServer {
    router: iroh::protocol::Router,
    pub addr: EndpointAddr,
}

impl LocalServer {
    /// Starts answering from `store` on `runtime`.
    pub fn start(
        runtime: &Runtime,
        store: std::sync::Arc<crate::store::Store>,
    ) -> anyhow::Result<Self> {
        let mut key = [0u8; 32];
        getrandom::fill(&mut key)?;
        let router = runtime.block_on(async {
            let endpoint = local_endpoint(SecretKey::from_bytes(&key), vec![ALPN.to_vec()]).await?;
            Ok::<_, anyhow::Error>(crate::server::router(endpoint, store))
        })?;
        let addr = router.endpoint().addr();
        Ok(Self { router, addr })
    }

    /// Its key, what clients call it by.
    pub fn host(&self) -> String {
        self.addr.id.to_string()
    }

    pub fn stop(self, runtime: &Runtime) {
        let _ = runtime.block_on(self.router.shutdown());
    }
}

/// A server's refusal as an error; anything else as is.
fn answer(response: Response) -> anyhow::Result<Response> {
    match response {
        Response::Error(error) => Err(error.into()),
        other => Ok(other),
    }
}

fn unexpected(response: &Response) -> anyhow::Error {
    anyhow::anyhow!("the server answered something else: {response:?}")
}

/// Whether `error` is the server's answer (not the connection failing).
fn is_answer(error: &anyhow::Error) -> bool {
    error.downcast_ref::<crate::ServerError>().is_some()
}

/// The server couldn't be reached.
#[derive(Debug, Clone, Copy)]
pub struct Unreachable;

impl std::fmt::Display for Unreachable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the device with the project can't be reached")
    }
}

impl std::error::Error for Unreachable {}

fn unreachable() -> anyhow::Error {
    Unreachable.into()
}

/// Whether `error` says the server couldn't be reached.
pub fn is_unreachable(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| cause.is::<Unreachable>())
}

/// The secret key in `path` (hex), made the first time and readable only by its owner.
pub fn load_or_create_key(path: &Path) -> io::Result<[u8; 32]> {
    if let Ok(text) = std::fs::read_to_string(path) {
        let text = text.trim();
        let mut key = [0u8; 32];
        if text.len() == 64 {
            for (ix, byte) in key.iter_mut().enumerate() {
                *byte = u8::from_str_radix(&text[ix * 2..ix * 2 + 2], 16)
                    .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "a broken key"))?;
            }
            return Ok(key);
        }
        return Err(io::Error::new(io::ErrorKind::InvalidData, "a broken key"));
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut key = [0u8; 32];
    getrandom::fill(&mut key).map_err(io::Error::other)?;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(path)?;
    io::Write::write_all(&mut file, crate::hex(&key).as_bytes())?;
    file.sync_all()?;
    Ok(key)
}

/// The public key (hex) of secret key `key`.
pub fn public_key(key: &[u8; 32]) -> String {
    SecretKey::from_bytes(key).public().to_string()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use pretty_assertions::assert_eq;

    use super::*;
    use crate::protocol::{Access, ErrorCode, ServerError};
    use crate::store::Store;

    fn key() -> [u8; 32] {
        let mut key = [0u8; 32];
        getrandom::fill(&mut key).unwrap();
        key
    }

    /// Other devices can't reach an endpoint made for tests, over IPv4 or IPv6 (macOS would
    /// also ask whether to allow incoming connections at every new build of the tests).
    #[test]
    fn a_local_endpoint_is_on_the_loopback_address_only() {
        let client = Client::start_local(key()).unwrap();
        let sockets = client.endpoint.bound_sockets();
        let addresses: Vec<_> = sockets.iter().map(std::net::SocketAddr::ip).collect();
        assert_eq!(addresses, [std::net::Ipv4Addr::LOCALHOST]);
        client.close();
    }

    /// A server and two clients on the loopback address, as over the Internet.
    #[test]
    fn two_members_share_files_through_a_server() {
        let dir = tempfile::tempdir().unwrap();
        let ann = Client::start_local(key()).unwrap();
        let bo = Client::start_local(key()).unwrap();
        let store = Arc::new(Store::open(&dir.path().join("server")).unwrap());
        store.add_owner(&ann.key()).unwrap();
        let server_key = SecretKey::from_bytes(&key());
        let router = ann.runtime().block_on(async {
            let endpoint = local_endpoint(server_key, vec![ALPN.to_vec()])
                .await
                .unwrap();
            crate::server::router(endpoint, store.clone())
        });
        let addr = router.endpoint().addr();
        let host = addr.id.to_string();
        ann.remember(addr.clone());
        bo.remember(addr);

        let Response::Project(project) = ann
            .call(
                &host,
                &Request::CreateProject {
                    name: "Trip".into(),
                    owner_name: "Ann".into(),
                },
            )
            .unwrap()
        else {
            panic!()
        };
        let file = dir.path().join("plan.md");
        std::fs::write(&file, "# Plan").unwrap();
        ann.put(&host, &project.id, "artifacts/plan.md", &file)
            .unwrap();

        // Bo isn't in it yet.
        let refused = bo
            .call(
                &host,
                &Request::List {
                    project: project.id.clone(),
                    path: String::new(),
                },
            )
            .unwrap_err();
        assert_eq!(
            refused.downcast_ref::<ServerError>().unwrap().code,
            ErrorCode::Forbidden
        );
        let Response::Invited { secret, .. } = ann
            .call(
                &host,
                &Request::Invite {
                    project: project.id.clone(),
                    name: "Bo".into(),
                    access: Access::Write,
                },
            )
            .unwrap()
        else {
            panic!()
        };
        bo.call(
            &host,
            &Request::Redeem {
                secret,
                name: "Bo".into(),
            },
        )
        .unwrap();
        let dest = dir.path().join("bo/plan.md");
        bo.get(&host, &project.id, "artifacts/plan.md", &dest)
            .unwrap();
        assert_eq!(std::fs::read_to_string(&dest).unwrap(), "# Plan");
        // Nothing half-written was left beside it.
        assert_eq!(std::fs::read_dir(dir.path().join("bo")).unwrap().count(), 1);

        ann.close();
        bo.close();
        ann.runtime().block_on(router.shutdown()).unwrap();
    }

    #[test]
    fn keys_are_kept_privately() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a/key");
        let key = load_or_create_key(&path).unwrap();
        assert_eq!(load_or_create_key(&path).unwrap(), key);
        assert_eq!(public_key(&key).len(), 64);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }
}
