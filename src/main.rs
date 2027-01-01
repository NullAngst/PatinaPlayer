fn main() { println!("hello {:?}", std::thread::spawn(|| std::env::args().count()).join()); }
