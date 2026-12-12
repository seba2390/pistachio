//! One Pistachio at a time for links: on Windows and Linux an invitation link
//! (`pistachio://join?...`) starts the app with the link as an argument. When Pistachio already
//! runs, that start hands the link to the running app ([`hand_over`]) and quits, instead of
//! opening a second copy. (macOS sends links to the running app itself.)
//!
//! The running app listens in its folder ([`listen`]): on Unix on a socket file, `instance.sock`;
//! on Windows (no Unix sockets in std) on a loopback port written, with a random token, to
//! `instance`. Wire format: the token (empty on Unix), a NUL byte, then the links, one per line.

use std::fs;
use std::io::{self, BufRead as _, BufReader, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

#[cfg(not(unix))]
use std::net::{TcpListener as Listener, TcpStream as Stream};
#[cfg(unix)]
use std::os::unix::net::{UnixListener as Listener, UnixStream as Stream};

/// How long a hand-over may take before the new start gives up and opens a window itself.
const TIMEOUT: Duration = Duration::from_secs(3);

#[cfg(unix)]
fn address_file(dir: &Path) -> PathBuf {
    dir.join("instance.sock")
}

#[cfg(not(unix))]
fn address_file(dir: &Path) -> PathBuf {
    dir.join("instance")
}

/// Sends `links` to the Pistachio running for app folder `dir`. Returns whether it took them.
pub fn hand_over(dir: &Path, links: &[String]) -> bool {
    match send(dir, links) {
        Ok(()) => true,
        Err(error) => {
            log::debug!("no running Pistachio took the link: {error}");
            false
        }
    }
}

fn send(dir: &Path, links: &[String]) -> io::Result<()> {
    let (mut stream, token) = connect(dir)?;
    stream.set_write_timeout(Some(TIMEOUT))?;
    stream.set_read_timeout(Some(TIMEOUT))?;
    stream.write_all(token.as_bytes())?;
    stream.write_all(&[0])?;
    stream.write_all(links.join("\n").as_bytes())?;
    stream.shutdown(std::net::Shutdown::Write)?;
    // The app answers `1` once it has the links.
    let mut answer = String::new();
    stream.read_to_string(&mut answer)?;
    if answer == "1" {
        Ok(())
    } else {
        Err(io::Error::other("the running app refused the link"))
    }
}

#[cfg(unix)]
fn connect(dir: &Path) -> io::Result<(Stream, String)> {
    Ok((Stream::connect(address_file(dir))?, String::new()))
}

#[cfg(not(unix))]
fn connect(dir: &Path) -> io::Result<(Stream, String)> {
    let text = fs::read_to_string(address_file(dir))?;
    let (port, token) = text
        .trim()
        .split_once(' ')
        .ok_or_else(|| io::Error::other("unreadable instance file"))?;
    let port: u16 = port.parse().map_err(io::Error::other)?;
    let address = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    Ok((
        Stream::connect_timeout(&address, TIMEOUT)?,
        token.to_owned(),
    ))
}

/// Listens for links handed over by later starts, in the background, and gives each to
/// `on_link`.
pub fn listen(dir: &Path, on_link: impl Fn(String) + Send + 'static) -> io::Result<()> {
    let (listener, token) = bind(dir)?;
    thread::Builder::new()
        .name("single-instance".into())
        .spawn(move || {
            for stream in listener.incoming().flatten() {
                if let Err(error) = receive(stream, &token, &on_link) {
                    log::warn!("a handed-over link: {error}");
                }
            }
        })?;
    Ok(())
}

fn receive(stream: Stream, token: &str, on_link: &impl Fn(String)) -> io::Result<()> {
    stream.set_read_timeout(Some(TIMEOUT))?;
    let mut reader = BufReader::new(&stream);
    let mut sent_token = Vec::new();
    reader.read_until(0, &mut sent_token)?;
    if sent_token.pop() != Some(0) || sent_token != token.as_bytes() {
        return Err(io::Error::other("wrong token"));
    }
    let mut text = String::new();
    reader.read_to_string(&mut text)?;
    for link in text.lines().filter(|line| line.starts_with("pistachio://")) {
        on_link(link.to_owned());
    }
    (&stream).write_all(b"1")
}

#[cfg(unix)]
fn bind(dir: &Path) -> io::Result<(Listener, String)> {
    fs::create_dir_all(dir)?;
    let path = address_file(dir);
    let mut tries = 0;
    loop {
        // A socket file left by a Pistachio that crashed: nothing answers on it.
        if path.exists() && Stream::connect(&path).is_err() {
            match fs::remove_file(&path) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
                _ => {}
            }
        }
        match Listener::bind(&path) {
            Ok(listener) => return Ok((listener, String::new())),
            // Something answered on the old socket for a moment: a closed listener can live on
            // briefly in a process that is just starting (seen in CI). Look again shortly.
            Err(error) if error.kind() == io::ErrorKind::AddrInUse && tries < BIND_TRIES => {
                tries += 1;
                thread::sleep(Duration::from_millis(20));
            }
            Err(error) => return Err(error),
        }
    }
}

/// How often `bind` looks again at a socket that answered: 20 ms apart, so 400 ms in all.
#[cfg(unix)]
const BIND_TRIES: u32 = 20;

#[cfg(not(unix))]
fn bind(dir: &Path) -> io::Result<(Listener, String)> {
    fs::create_dir_all(dir)?;
    let listener = Listener::bind(("127.0.0.1", 0))?;
    let token = random_token();
    let port = listener.local_addr()?.port();
    fs::write(address_file(dir), format!("{port} {token}"))?;
    Ok((listener, token))
}

/// 32 hex characters; std seeds each `RandomState` from the OS random source.
#[cfg(not(unix))]
fn random_token() -> String {
    use std::fmt::Write as _;
    use std::hash::{BuildHasher as _, Hasher as _};
    let mut token = String::new();
    for _ in 0..2 {
        let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
        hasher.write_u32(std::process::id());
        let _ = write!(token, "{:016x}", hasher.finish());
    }
    token
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::time::Duration;

    use crate::app::single_instance::{hand_over, listen};

    #[test]
    fn a_link_reaches_the_running_app() {
        let dir = tempfile::tempdir().unwrap();
        // Nothing runs yet: the new start opens a window itself.
        assert!(!hand_over(
            dir.path(),
            &["pistachio://join?project=a".into()]
        ));

        let (tx, rx) = mpsc::channel();
        listen(dir.path(), move |link| tx.send(link).unwrap()).unwrap();
        let links = vec![
            "pistachio://join?project=a".to_owned(),
            "not a link".to_owned(),
        ];
        assert!(hand_over(dir.path(), &links));
        let got = rx.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(got, "pistachio://join?project=a");
        assert!(rx.recv_timeout(Duration::from_millis(100)).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_crashed_apps_socket_is_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("instance.sock");
        drop(std::os::unix::net::UnixListener::bind(&path).unwrap());
        assert!(path.exists());
        let (tx, rx) = mpsc::channel();
        listen(dir.path(), move |link| tx.send(link).unwrap()).unwrap();
        assert!(hand_over(
            dir.path(),
            &["pistachio://join?project=b".into()]
        ));
        assert!(rx.recv_timeout(Duration::from_secs(3)).is_ok());
    }

    /// An old socket that still answers for a moment (a closed listener held by a process
    /// that is just starting) is replaced once it stops.
    #[cfg(unix)]
    #[test]
    fn a_socket_that_answers_for_a_moment_is_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("instance.sock");
        let old = std::os::unix::net::UnixListener::bind(&path).unwrap();
        let closer = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(60));
            drop(old);
        });
        let (tx, rx) = mpsc::channel();
        listen(dir.path(), move |link| tx.send(link).unwrap()).unwrap();
        closer.join().unwrap();
        assert!(hand_over(
            dir.path(),
            &["pistachio://join?project=c".into()]
        ));
        assert!(rx.recv_timeout(Duration::from_secs(3)).is_ok());
    }
}
