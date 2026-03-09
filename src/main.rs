use std::cell::UnsafeCell;

use nknb_ringbuf::buf::RingBuf;

fn main() {
    let rb = RingBuf::<i32>::new(8usize);
    println!("{:#?}", rb);
}
