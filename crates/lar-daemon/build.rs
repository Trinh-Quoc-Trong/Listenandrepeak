//! Gom thư viện nhận dạng vào `target/<profile>/lib/listenandrepeak`, và chỉ cho file chạy tìm ở đó.
//! Gói `.deb` đặt chúng ở `/usr/lib/listenandrepeak`, cũng khớp với đường dẫn tương đối thứ hai.
use std::{env, fs, path::Path};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    for at in ["$ORIGIN/lib/listenandrepeak", "$ORIGIN/../lib/listenandrepeak"] {
        println!("cargo:rustc-link-arg=-Wl,-rpath,{at}");
    }
    let out = env::var("OUT_DIR").unwrap();
    let profile = env::var("PROFILE").unwrap();
    let top = Path::new(&out).ancestors().find(|p| p.ends_with(&profile)).expect("thư mục target");
    let dest = top.join("lib/listenandrepeak");
    let _ = fs::remove_dir_all(&dest);
    fs::create_dir_all(&dest).unwrap();
    for key in ["DEP_TRANSCRIBE_CPP_RUNTIME_DIR", "DEP_TRANSCRIBE_CPP_MODULE_DIR"] {
        println!("cargo:rerun-if-env-changed={key}");
        let dir = env::var(key).unwrap_or_else(|_| panic!("thiếu {key}"));
        for e in fs::read_dir(&dir).unwrap() {
            let p = e.unwrap().path();
            let name = p.file_name().unwrap().to_str().unwrap();
            if name.contains(".so") {
                fs::copy(&p, dest.join(name)).unwrap();
            }
        }
    }
}
