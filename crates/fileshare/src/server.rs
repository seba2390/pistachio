//! The server's side of a connection: each stream is one request, answered from the
//! [`Store`] as the connection's own key (iroh checks it in the handshake).

use std::sync::Arc;

use iroh::endpoint::{Connection, presets};
use iroh::protocol::{AcceptError, ProtocolHandler, Router};
use iroh::{Endpoint, SecretKey};
use md5::{Digest as _, Md5};
use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _};

use crate::protocol::{Request, Response, ServerError, read_frame, write_frame};
use crate::store::{PURGE_EVERY, Store};
use crate::{ALPN, hex};

/// Answers the request on one stream from `peer` (their key, hex).
pub async fn handle<R, W>(
    store: Arc<Store>,
    peer: String,
    recv: &mut R,
    send: &mut W,
) -> anyhow::Result<()>
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
{
    let request: Request = read_frame(recv).await?;
    match request {
        Request::Put {
            project,
            path,
            size,
        } => {
            let response = match receive(store, peer, project, path, size, recv).await {
                Ok(entry) => Response::Entry(entry),
                Err(error) => Response::Error(error),
            };
            write_frame(send, &response).await?;
        }
        Request::Get { project, path } => {
            let opened = {
                let store = store.clone();
                tokio::task::spawn_blocking(move || store.open_file(&peer, &project, &path)).await?
            };
            match opened {
                Ok((file, size)) => {
                    write_frame(send, &Response::File { size }).await?;
                    let mut file = tokio::fs::File::from_std(file).take(size);
                    let copied = tokio::io::copy(&mut file, send).await?;
                    anyhow::ensure!(copied == size, "the file changed while it was read");
                }
                Err(error) => write_frame(send, &Response::Error(error)).await?,
            }
        }
        request => {
            let response =
                tokio::task::spawn_blocking(move || answer(&store, &peer, request)).await?;
            write_frame(send, &response).await?;
        }
    }
    send.flush().await?;
    Ok(())
}

/// Writes the `size` bytes coming on `recv` to file `path` of `project`.
async fn receive<R: AsyncRead + Unpin>(
    store: Arc<Store>,
    peer: String,
    project: String,
    path: String,
    size: u64,
    recv: &mut R,
) -> Result<crate::Entry, ServerError> {
    let upload = {
        let store = store.clone();
        tokio::task::spawn_blocking(move || store.begin_put(&peer, &project, &path, size))
            .await
            .map_err(ServerError::internal)??
    };
    let mut file = tokio::fs::File::from_std(upload.file.try_clone()?);
    let mut hasher = Md5::new();
    let mut written = 0u64;
    let mut buf = vec![0u8; 1 << 16];
    let copied: std::io::Result<()> = async {
        while written < size {
            let want = usize::try_from(size - written)
                .unwrap_or(usize::MAX)
                .min(buf.len());
            let read = recv.read(&mut buf[..want]).await?;
            if read == 0 {
                break;
            }
            hasher.update(&buf[..read]);
            file.write_all(&buf[..read]).await?;
            written += read as u64;
        }
        file.flush().await
    }
    .await;
    drop(file);
    if let Err(error) = copied {
        store.abort_put(upload);
        return Err(error.into());
    }
    let md5 = hex(&hasher.finalize());
    tokio::task::spawn_blocking(move || store.finish_put(upload, written, md5))
        .await
        .map_err(ServerError::internal)?
}

/// The answer to a request without file bytes.
pub fn answer(store: &Store, peer: &str, request: Request) -> Response {
    let result = match request {
        Request::Hello => return store.hello(peer),
        Request::CreateProject { name, owner_name } => store
            .create_project(peer, &name, &owner_name)
            .map(Response::Project),
        Request::DeleteProject { project } => store
            .delete_project(peer, &project)
            .map(|()| Response::Done),
        Request::List { project, path } => store
            .list(peer, &project, &path)
            .map(|entries| Response::Entries { entries }),
        Request::MakeFolder { project, path } => store
            .make_folder(peer, &project, &path)
            .map(Response::Entry),
        Request::Trash { project, path } => {
            store.trash(peer, &project, &path).map(|()| Response::Done)
        }
        Request::Members { project } => store
            .members(peer, &project)
            .map(|(members, invites)| Response::Members { members, invites }),
        Request::Invite {
            project,
            name,
            access,
        } => store
            .invite(peer, &project, &name, access)
            .map(|(invite, secret)| Response::Invited { invite, secret }),
        Request::CancelInvite { project, invite } => store
            .cancel_invite(peer, &project, &invite)
            .map(|()| Response::Done),
        Request::Peek { secret } => store.peek(&secret),
        Request::Redeem { secret, name } => {
            store.redeem(peer, &secret, &name).map(Response::Project)
        }
        Request::SetAccess {
            project,
            member,
            access,
        } => store
            .set_access(peer, &project, &member, access)
            .map(|()| Response::Done),
        Request::Remove { project, member } => store
            .remove(peer, &project, &member)
            .map(|()| Response::Done),
        Request::Leave { project } => store.leave(peer, &project).map(|()| Response::Done),
        Request::Put { .. } | Request::Get { .. } => Err(ServerError::new(
            crate::ErrorCode::Invalid,
            "file requests carry bytes",
        )),
    };
    result.unwrap_or_else(Response::Error)
}

/// Takes a connection's streams, each a request.
#[derive(Clone)]
pub struct Handler {
    store: Arc<Store>,
}

impl std::fmt::Debug for Handler {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Handler")
            .field("root", &self.store.root())
            .finish()
    }
}

impl Handler {
    pub fn new(store: Arc<Store>) -> Self {
        Self { store }
    }
}

impl ProtocolHandler for Handler {
    async fn accept(&self, connection: Connection) -> Result<(), AcceptError> {
        let peer = connection.remote_id().to_string();
        log::info!("{} connected", &peer[..8]);
        while let Ok((mut send, mut recv)) = connection.accept_bi().await {
            let (store, peer) = (self.store.clone(), peer.clone());
            tokio::spawn(async move {
                match handle(store, peer, &mut recv, &mut send).await {
                    Ok(()) => {
                        let _ = send.finish();
                    }
                    Err(error) => {
                        log::warn!("a request failed: {error:#}");
                        let _ = send.reset(0u32.into());
                    }
                }
            });
        }
        Ok(())
    }
}

/// Starts answering on an endpoint with `key`, reachable through n0's relays and lookup.
pub async fn start(store: Arc<Store>, key: SecretKey) -> anyhow::Result<Router> {
    let endpoint = Endpoint::builder(presets::N0)
        .secret_key(key)
        .alpns(vec![ALPN.to_vec()])
        .bind()
        .await?;
    Ok(router(endpoint, store))
}

/// Answers on `endpoint`.
pub fn router(endpoint: Endpoint, store: Arc<Store>) -> Router {
    Router::builder(endpoint)
        .accept(ALPN, Handler::new(store))
        .spawn()
}

/// Runs the server until it is stopped: answers, and empties the trash once a day.
pub async fn run(store: Arc<Store>, key: SecretKey) -> anyhow::Result<()> {
    let router = start(store.clone(), key).await?;
    log::info!("serving as {}", router.endpoint().id());
    loop {
        let purging = store.clone();
        let _ = tokio::task::spawn_blocking(move || purging.purge()).await;
        tokio::time::sleep(PURGE_EVERY).await;
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;
    use crate::protocol::Access;

    const ANN: &str = "aa00000000000000000000000000000000000000000000000000000000000000";

    #[tokio::test]
    async fn a_file_goes_up_and_comes_down_over_a_stream() {
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(Store::open(dir.path()).unwrap());
        store.add_owner(ANN).unwrap();
        let id = store.create_project(ANN, "P", "Ann").unwrap().id;

        let (mut client, mut server) = tokio::io::duplex(1 << 16);
        let request = Request::Put {
            project: id.clone(),
            path: "artifacts/a.txt".into(),
            size: 5,
        };
        write_frame(&mut client, &request).await.unwrap();
        client.write_all(b"hello").await.unwrap();
        let (mut recv, mut send) = tokio::io::split(&mut server);
        handle(store.clone(), ANN.into(), &mut recv, &mut send)
            .await
            .unwrap();
        let Response::Entry(entry) = read_frame(&mut client).await.unwrap() else {
            panic!()
        };
        assert_eq!(entry.size, 5);

        let (mut client, mut server) = tokio::io::duplex(1 << 16);
        let request = Request::Get {
            project: id.clone(),
            path: "artifacts/a.txt".into(),
        };
        write_frame(&mut client, &request).await.unwrap();
        let (mut recv, mut send) = tokio::io::split(&mut server);
        handle(store.clone(), ANN.into(), &mut recv, &mut send)
            .await
            .unwrap();
        let response: Response = read_frame(&mut client).await.unwrap();
        assert_eq!(response, Response::File { size: 5 });
        let mut bytes = vec![0u8; 5];
        client.read_exact(&mut bytes).await.unwrap();
        assert_eq!(bytes, b"hello");

        // A stranger gets nothing.
        let stranger = "dd00000000000000000000000000000000000000000000000000000000000000";
        let refused = answer(
            &store,
            stranger,
            Request::Invite {
                project: id,
                name: String::new(),
                access: Access::Write,
            },
        );
        assert!(matches!(refused, Response::Error(_)));
    }
}
