fn main() {
    println!("cargo::rerun-if-changed=native");
    let mut b = cc::Build::new();
    b.cpp(true)
        .std("c++14")
        .file("native/shim.cpp")
        .include("native")
        .warnings(false)
        .flag_if_supported("/EHsc");
    // The phase vocoder is unusably slow without optimisation, so never build it as debug code.
    b.opt_level(2).define("NDEBUG", None);
    b.compile("kara_stretch");
}
