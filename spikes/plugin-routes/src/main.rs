//! Time per step of one small and one grid block by each way a plugin could
//! run; see README.md.
mod kernel;
fn by(x: &[f64]) -> &[u8] {
    unsafe { std::slice::from_raw_parts(x.as_ptr() as *const u8, x.len() * 8) }
}
fn bym(x: &mut [f64]) -> &mut [u8] {
    unsafe { std::slice::from_raw_parts_mut(x.as_mut_ptr() as *mut u8, x.len() * 8) }
}
use std::{io::*, process::*, time::Instant};
use wasmtime::*;
/// Microseconds per call, the best of seven rounds of `k`.
fn best(k: usize, mut f: impl FnMut()) -> f64 {
    (0..7)
        .map(|_| {
            let t = Instant::now();
            for _ in 0..k {
                f()
            }
            t.elapsed().as_secs_f64() / k as f64 * 1e6
        })
        .fold(f64::MAX, f64::min)
}
/// Best time per exchange with a program that reads and writes `x` through pipes.
fn proc_(mut c: Command, x: &mut Vec<f64>, k: usize) -> f64 {
    let mut p = c
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let (mut i, mut o) = (p.stdin.take().unwrap(), p.stdout.take().unwrap());
    let mut f = || {
        i.write_all(by(x)).unwrap();
        o.read_exact(bym(x)).unwrap();
    };
    for _ in 0..5 {
        f()
    }
    let r = best(k, &mut f);
    drop(f);
    drop(i);
    p.wait().unwrap();
    r
}
fn main() {
    let x0 = [0.0, 0.0, 0.1, 0.0, 0.1, 1e-6];
    let mut x = x0.to_vec();
    println!(
        "rust                   small {:9.3} us",
        best(200000, || kernel::small(
            std::hint::black_box(&mut x),
            0.1,
            1e-6
        ))
    );
    for file in ["block.wasm", "simd.wasm"] {
        println!("== {file}");
        let wasm = std::fs::read(file).unwrap();
        for (nan, guard, fuel) in [
            (false, false, false),
            (false, true, false),
            (false, false, true),
            (true, false, false),
        ] {
            let mut c = Config::new();
            c.cranelift_nan_canonicalization(nan)
                .epoch_interruption(guard)
                .consume_fuel(fuel)
                .relaxed_simd_deterministic(true);
            let e = Engine::new(&c).unwrap();
            let t = Instant::now();
            let m = Module::new(&e, &wasm).unwrap();
            let ct = t.elapsed().as_secs_f64() * 1e3;
            let mut s = Store::new(&e, ());
            if guard {
                s.set_epoch_deadline(1)
            }
            if fuel {
                s.set_fuel(u64::MAX).unwrap()
            };
            let i = Instance::new(&mut s, &m, &[]).unwrap();
            let mem = i.get_memory(&mut s, "memory").unwrap();
            let room = i.get_typed_func::<i32, i32>(&mut s, "room").unwrap();
            let small = i
                .get_typed_func::<(i32, f64, f64), ()>(&mut s, "small")
                .unwrap();
            let grid = i
                .get_typed_func::<(i32, i32, i32), ()>(&mut s, "grid")
                .unwrap();
            let name = if fuel {
                "wasm, fuel          "
            } else if guard {
                "wasm, epochs        "
            } else if nan {
                "wasm, nan           "
            } else {
                "wasm, plain         "
            };
            let p = room.call(&mut s, 4).unwrap();
            let mut x = x0.to_vec();
            let put = |s: &mut Store<()>, p: i32, x: &[f64]| {
                mem.data_mut(s)[p as usize..][..x.len() * 8].copy_from_slice(by(x))
            };
            let get = |s: &Store<()>, p: i32, x: &mut [f64]| {
                let k = x.len() * 8;
                bym(x).copy_from_slice(&mem.data(s)[p as usize..][..k])
            };
            println!(
                "{name}  small {:9.3} us  (module compiled in {ct:.1} ms)",
                best(200000, || {
                    put(&mut s, p, &x[..4]);
                    small.call(&mut s, (p, 0.1, 1e-6)).unwrap();
                    get(&s, p, &mut x[..4])
                })
            );
            let (mut a, mut b) = (vec![0.0, 0.0, 0.1, 0.0], vec![0.0, 0.0, 0.1, 0.0]);
            let mut same = 0;
            for _ in 0..100000 {
                kernel::small(&mut a, 0.1, 1e-6);
                put(&mut s, p, &b);
                small.call(&mut s, (p, 0.1, 1e-6)).unwrap();
                get(&s, p, &mut b);
                if by(&a) == by(&b) {
                    same += 1
                }
            }
            println!("   steps with the same bits: {same} of 100000, at {a:?}");
            for n in [128usize, 512] {
                let (p, q) = (
                    room.call(&mut s, (n * n) as i32).unwrap(),
                    room.call(&mut s, (n * n) as i32).unwrap(),
                );
                let mut x: Vec<f64> = (0..n * n).map(|i| (i % 97) as f64).collect();
                println!(
                    "{name} grid {n} inside only {:9.1} us",
                    best(60, || { grid.call(&mut s, (p, q, n as i32)).unwrap() })
                );
                println!(
                    "{name} grid {n} {:9.1} us",
                    best(60, || {
                        put(&mut s, p, &x);
                        grid.call(&mut s, (p, q, n as i32)).unwrap();
                        get(&s, q, &mut x)
                    })
                );
            }
        }
    }
    for n in [128usize, 512] {
        let mut x: Vec<f64> = (0..n * n).map(|i| (i % 97) as f64).collect();
        let mut y = x.clone();
        println!(
            "rust                 grid {n} {:9.1} us",
            best(60, || {
                kernel::grid(&x, &mut y, n);
                std::mem::swap(&mut x, &mut y)
            })
        );
    }
    for py in [false, true] {
        for n in [0usize, 128, 512] {
            let mut c = if py {
                let mut c = Command::new("python3");
                c.arg("block.py");
                c
            } else {
                Command::new(std::env::current_exe().unwrap().with_file_name("child"))
            };
            c.arg(n.to_string());
            let mut x = if n == 0 {
                x0.to_vec()
            } else {
                (0..n * n).map(|i| (i % 97) as f64).collect()
            };
            println!(
                "process, {} {} {:9.1} us",
                if py { "python" } else { "rust  " },
                if n == 0 {
                    "small   ".into()
                } else {
                    format!("grid {n}")
                },
                proc_(c, &mut x, if n == 0 { 3000 } else { 60 })
            );
        }
    }
}
