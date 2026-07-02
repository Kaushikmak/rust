extern crate mio;
use std::usize;

use mio::*;

struct WebSocketServer;

impl Handler for WebSocketServer{
    type Timeout: usize;
    type Message: ();
}

fn main() {
    println!("Hello, world!");
}
