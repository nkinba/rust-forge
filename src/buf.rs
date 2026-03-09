use std::{
    cell::UnsafeCell,
    mem::MaybeUninit,
    sync::atomic::{AtomicUsize, Ordering::{Release, Acquire, Relaxed}},
};

#[derive(Debug)]
#[repr(align(64))]
struct CacheAligned(AtomicUsize);


#[derive(Debug)]
pub struct RingBuf<T> {
    tail: CacheAligned,
    head: CacheAligned,
    capacity: usize,
    container: Box<[UnsafeCell<MaybeUninit<T>>]>,
}

// SAFETY: SPSC에서 동시 슬롯 접근이 존재하지 않음.
unsafe impl<T: Send> Send for RingBuf<T> {}
unsafe impl<T: Sync> Sync for RingBuf<T> {}

impl<T> RingBuf<T> {
    pub fn new(capacity: usize) -> Result<Self, String> {
        if (capacity == 0) || (capacity & (capacity - 1) != 0) {
            return Err("Capacity should be larger than zero and exponential of two".to_string());

        }
        Ok(Self {
            container: (0..capacity)
                .map(|_| UnsafeCell::new(MaybeUninit::uninit()))
                .collect::<Vec<_>>()
                .into_boxed_slice(),
            capacity,
            head: CacheAligned(AtomicUsize::new(0)),
            tail: CacheAligned(AtomicUsize::new(0)),
        })
    }

    fn wrap(&self, index: usize) -> usize {
        index & (self.capacity - 1)
    }

    pub fn is_empty(&self) -> bool {
        self.head.0.load(Acquire) == self.tail.0.load(Relaxed)
    }

    pub fn is_full(&self) -> bool {
        self.head.0.load(Relaxed) - self.tail.0.load(Acquire) == self.capacity
    }

    pub fn push(&self, data: T) -> Result<usize, String> {
        if self.is_full() {
            return Err("Buffer is full.".to_string());
        }

        let current_head_index = self.wrap(self.head.0.load(Relaxed));
        let head_pointer = self.container[current_head_index].get();

        /*
            SAFETY: RingBuf는 SPSC 방식을 사용합니다.
            즉 Single Producer, Single Consumer이므로 read, write를 수행하는 thread는 각각 하나입니다. 
            Producer는 wrap(head) 슬롯에 write를, Consumer는 wrap(tail) 슬롯에 read를 수행합니다.
            is_full이 true가 아닌 이상(head - tail < capacity), write, read가 수행되는 슬롯은 서로 다른 위치가 됩니다.
         */
        unsafe {
            head_pointer.write(MaybeUninit::new(data));
        }

        self.head.0.fetch_add(1, Release);

        Ok(self.head.0.load(Relaxed))
    }

    pub fn pop(&self) -> Result<T, String> {
        if self.is_empty() {
            return Err("Buffer is empty.".to_string());
        }

        let current_tail_index = self.wrap(self.tail.0.load(Relaxed));
        let tail_pointer = self.container[current_tail_index].get();

        /*
            SAFETY: is_empty를 통해 read할 slot에 데이터가 있는지 사전에 검사함
            즉, head > tail임이 보장된 상황에서 assume_init()이 수행된다.
         */
        unsafe {
            let data = tail_pointer.read();
            self.tail.0.fetch_add(1, Release);
            Ok(data.assume_init())
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{sync::Arc, thread};

    use super::*;

    fn setup(capacity: usize) -> RingBuf<u32> {
        RingBuf::new(capacity).unwrap()
    }

    #[test]
    fn test_push_and_pop() {
        let buf = setup(4);

        let _ = buf.push(10);
        let _ = buf.push(7);
        let _ = buf.push(1);
        let _ = buf.push(25);
        println!("{buf:#?}");

        let _ = buf.push(3);
        println!("{buf:#?}");
        assert_eq!(buf.pop(), Ok(10));

        let _ = buf.pop();
        let _ = buf.pop();
        assert_eq!(buf.push(3), Ok(5));
        println!("{buf:#?}");
    }

    #[test]
    fn test_multi_thread() {
        const CAPACITY: usize = 8;

        let buf = Arc::new(setup(CAPACITY));
        let buf_clone = Arc::clone(&buf);

        let handle = thread::spawn(move || {
            let mut pushed: Vec<u32> = Vec::new();
            let mut push_data = 1;
            let mut push_trial_counter = 0;    

            while buf_clone.head.0.load(Acquire) < CAPACITY {
                push_trial_counter += 1;
                match buf_clone.push(push_data) {
                    Ok(_) => {
                        println!("push_trial[{}]: data:{}, head: {}",  push_trial_counter.to_string(), push_data.to_string(), buf_clone.head.0.load(Acquire));
                        pushed.push(push_data);
                        push_data += 1;
                    }
                    Err(e) => {
                        println!("push_trial[{}]: {}", push_trial_counter, e);
                    }
                }
            }
            pushed
        });

        let mut poped: Vec<u32> = Vec::new();
        let mut pop_trial_counter = 0;

        while buf.tail.0.load(Acquire) < CAPACITY {
            pop_trial_counter += 1;
            match buf.pop() {
                Ok(data) => {
                    println!("pop_trial[{}]: data:{}, tail: {}",  pop_trial_counter.to_string(), data.to_string(), buf.tail.0.load(Acquire));
                    poped.push(data);
                }
                Err(e) => {
                    println!("pop_trial[{}]: {}", pop_trial_counter, e);
                }
            }
        }

        let pushed = handle.join().unwrap();
        
        assert_eq!(poped.len(), pushed.len());
        for i in 0..CAPACITY {
            assert_eq!(pushed[i], poped[i]);
        }

    }
}
