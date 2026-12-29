//! 経過時間。WASMでは標準の時計が使えないので、JavaScript側から時刻をもらう。

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    #[derive(Clone, Copy)]
    pub struct Clock(std::time::Instant);
    impl Clock {
        pub fn start() -> Clock {
            Clock(std::time::Instant::now())
        }
        pub fn elapsed_ms(&self) -> u64 {
            self.0.elapsed().as_millis() as u64
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod imp {
    #[link(wasm_import_module = "env")]
    extern "C" {
        /// `performance.now()` を渡す。
        fn now_ms() -> f64;
    }
    #[derive(Clone, Copy)]
    pub struct Clock(f64);
    impl Clock {
        pub fn start() -> Clock {
            Clock(unsafe { now_ms() })
        }
        pub fn elapsed_ms(&self) -> u64 {
            (unsafe { now_ms() } - self.0).max(0.0) as u64
        }
    }
}

pub use imp::Clock;
