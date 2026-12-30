//! A network between two players that stops for a while, or loses its
//! connections.

use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A network with everything that goes between two players on it.
#[derive(Default)]
pub struct Net {
    /// Nothing gets across until then.
    until: Mutex<Option<Instant>>,
    open: Mutex<Vec<TcpStream>>,
}

impl Net {
    pub fn stall(&self, t: Duration) {
        *self.until.lock().unwrap() = Some(Instant::now() + t);
    }

    #[allow(dead_code, reason = "not every test file does")]
    pub fn reset(&self) {
        for s in self.open.lock().unwrap().drain(..) {
            let _ = s.shutdown(Shutdown::Both);
        }
    }

    fn wait(&self) {
        while self
            .until
            .lock()
            .unwrap()
            .is_some_and(|t| Instant::now() < t)
        {
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn carry(&self, mut from: TcpStream, mut to: TcpStream) {
        let mut buf = [0; 16 * 1024];
        while let Ok(n) = from.read(&mut buf) {
            self.wait();
            if n == 0 || to.write_all(&buf[..n]).is_err() {
                break;
            }
        }
        let _ = to.shutdown(Shutdown::Both);
    }

    /// A way to `to` that goes over it.
    pub fn to(self: &Arc<Self>, to: &str) -> String {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap().to_string();
        let (net, to) = (self.clone(), to.to_string());
        std::thread::spawn(move || {
            for a in l.incoming() {
                let (net, to, a) = (net.clone(), to.clone(), a.unwrap());
                std::thread::spawn(move || {
                    net.wait();
                    let Ok(b) = TcpStream::connect(to) else {
                        return;
                    };
                    for s in [&a, &b] {
                        s.set_nodelay(true).unwrap();
                        net.open.lock().unwrap().push(s.try_clone().unwrap());
                    }
                    let (a2, b2) = (a.try_clone().unwrap(), b.try_clone().unwrap());
                    let back = net.clone();
                    std::thread::spawn(move || back.carry(b2, a2));
                    net.carry(a, b);
                });
            }
        });
        addr
    }
}
