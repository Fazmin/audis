//! One running copy at a time. The first copy listens on a loopback port; a second copy asks it
//! to show its window and exits.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::time::Duration;

const PORT: u16 = 47_853;
const ASK: &[u8] = b"audis:show\n";
const REPLY: &[u8] = b"audis:ok\n";

/// Returns `false` if another copy is already running (it has been asked to show itself).
pub fn acquire(on_show: impl Fn() + Send + 'static) -> bool {
    acquire_on(PORT, on_show)
}

fn acquire_on(port: u16, on_show: impl Fn() + Send + 'static) -> bool {
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let Ok(listener) = TcpListener::bind(addr) else {
        // The reply tells Audis apart from an unrelated program that happens to use the port.
        return !ask(addr);
    };
    std::thread::spawn(move || {
        for mut s in listener.incoming().flatten() {
            let _ = s.set_read_timeout(Some(Duration::from_millis(500)));
            let mut buf = [0u8; ASK.len()];
            if s.read_exact(&mut buf).is_ok() && buf == ASK {
                let _ = s.write_all(REPLY);
                on_show();
            }
        }
    });
    true
}

fn ask(addr: SocketAddr) -> bool {
    let Ok(mut s) = TcpStream::connect_timeout(&addr, Duration::from_millis(500)) else { return false };
    let _ = s.set_read_timeout(Some(Duration::from_millis(1000)));
    let mut buf = [0u8; REPLY.len()];
    s.write_all(ASK).is_ok() && s.read_exact(&mut buf).is_ok() && buf == REPLY
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_copy_shows_the_first() {
        let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap().local_addr().unwrap().port();
        let (tx, rx) = std::sync::mpsc::channel();
        assert!(acquire_on(port, move || tx.send(()).unwrap()));
        assert!(!acquire_on(port, || ()));
        rx.recv_timeout(Duration::from_secs(2)).expect("first copy was asked to show");
    }

    #[test]
    fn unrelated_program_on_the_port_does_not_block_startup() {
        let other = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        assert!(acquire_on(other.local_addr().unwrap().port(), || ()));
    }
}
